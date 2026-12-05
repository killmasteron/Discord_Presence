//! Validación de la actividad antes de enviarla.
//!
//! Límites verificados contra el cliente real (`docs/RESEARCH.md` §4 y §12) y reglas de
//! `docs/DECISIONS.md` D-009. La app es **más estricta que Discord** cuando Discord
//! aceptaría algo que se ve mal:
//!
//! - Las longitudes se miden en **unidades UTF-16** (como Discord) sobre el texto
//!   recortado; un texto de solo espacios cuenta como vacío y el campo se omite.
//! - Las URL deben ser absolutas `http(s)://`, ASCII y sin credenciales; `http://` se
//!   acepta con aviso. Una URL de imagen externa tiene como máximo 256 caracteres
//!   (Discord falla con `1000 Unknown Error` por encima, aunque su esquema admita 300).
//! - Se rechazan los caracteres de control y las combinaciones incoherentes (`end` no
//!   posterior a `start`, grupo con 0 miembros o con más miembros que el máximo…).
//!
//! La validación devuelve **todas** las incidencias, con su campo y su tipo, para que la
//! UI las traduzca. Las de gravedad [`Severity::Warning`] no impiden el envío.

use std::fmt;
use std::net::Ipv6Addr;
use std::ops::RangeInclusive;

use thiserror::Error;

use super::activity::{
    Activity, ActivityImage, Button, Party, StatusDisplayType, TextLine, Timestamps,
    ValidatedActivity,
};

/// Límites de cada campo (longitudes en unidades UTF-16).
pub mod limits {
    use std::ops::RangeInclusive;

    /// `name`.
    pub const NAME: RangeInclusive<usize> = 1..=128;
    /// `details`, `state`, `large_text`, `small_text` y `party.id`.
    pub const TEXT: RangeInclusive<usize> = 2..=128;
    /// `details_url`, `state_url`, `large_url` y `small_url`.
    pub const LINK_URL_MAX: usize = 256;
    /// Clave de asset en `large_image`/`small_image`.
    pub const ASSET_KEY: RangeInclusive<usize> = 1..=300;
    /// URL externa en `large_image`/`small_image` (verificado: 257 ya falla).
    pub const IMAGE_URL_MAX: usize = 256;
    /// Número máximo de botones.
    pub const BUTTONS_MAX: usize = 2;
    /// Etiqueta de botón.
    pub const BUTTON_LABEL: RangeInclusive<usize> = 1..=32;
    /// URL de botón.
    pub const BUTTON_URL_MAX: usize = 512;
    /// Marca de tiempo mínima en ms (26/04/1970). Por debajo, un valor de 10 cifras o
    /// menos lo interpretaría Discord como segundos (V53).
    pub const TIMESTAMP_MIN_MS: u64 = 10_000_000_000;
    /// Marca de tiempo máxima en ms (31/12/9999 23:59:59.999 UTC).
    pub const TIMESTAMP_MAX_MS: u64 = 253_402_300_799_999;
    /// Máximo de `party.size` (los SDK de Discord lo tratan como `int32`).
    pub const PARTY_SIZE_MAX: u32 = 2_147_483_647;
}

/// Longitud de un texto tal como la mide Discord (unidades UTF-16).
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Campo al que se refiere una incidencia (con el nombre que tiene en el protocolo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    /// `name`.
    Name,
    /// `status_display_type`.
    StatusDisplayType,
    /// `details`.
    Details,
    /// `details_url`.
    DetailsUrl,
    /// `state`.
    State,
    /// `state_url`.
    StateUrl,
    /// `timestamps.start`.
    TimestampStart,
    /// `timestamps.end`.
    TimestampEnd,
    /// `assets.large_image`.
    LargeImage,
    /// `assets.large_text`.
    LargeText,
    /// `assets.large_url`.
    LargeUrl,
    /// `assets.small_image`.
    SmallImage,
    /// `assets.small_text`.
    SmallText,
    /// `assets.small_url`.
    SmallUrl,
    /// `party.id`.
    PartyId,
    /// `party.size`.
    PartySize,
    /// `buttons` en conjunto.
    Buttons,
    /// Un botón entero (índice desde 0).
    Button(usize),
    /// Etiqueta de un botón.
    ButtonLabel(usize),
    /// URL de un botón.
    ButtonUrl(usize),
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Name => "name",
            Self::StatusDisplayType => "status_display_type",
            Self::Details => "details",
            Self::DetailsUrl => "details_url",
            Self::State => "state",
            Self::StateUrl => "state_url",
            Self::TimestampStart => "timestamps.start",
            Self::TimestampEnd => "timestamps.end",
            Self::LargeImage => "assets.large_image",
            Self::LargeText => "assets.large_text",
            Self::LargeUrl => "assets.large_url",
            Self::SmallImage => "assets.small_image",
            Self::SmallText => "assets.small_text",
            Self::SmallUrl => "assets.small_url",
            Self::PartyId => "party.id",
            Self::PartySize => "party.size",
            Self::Buttons => "buttons",
            Self::Button(i) => return write!(f, "buttons[{i}]"),
            Self::ButtonLabel(i) => return write!(f, "buttons[{i}].label"),
            Self::ButtonUrl(i) => return write!(f, "buttons[{i}].url"),
        };
        f.write_str(name)
    }
}

/// Gravedad de una incidencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// Impide el envío.
    Error,
    /// Informativa: se envía igualmente.
    Warning,
}

/// Tipo de incidencia (la UI las traduce; el `Display` es técnico, en español).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum IssueKind {
    /// El campo está vacío o solo tiene espacios: se omite (aviso).
    #[error("vacío: se omite")]
    EmptyOmitted,
    /// El campo depende de otro que falta (URL o texto de una línea o imagen omitida):
    /// se omite (aviso).
    #[error("se omite porque falta el campo al que acompaña")]
    OrphanOmitted,
    /// Campo obligatorio vacío.
    #[error("obligatorio")]
    Required,
    /// Contiene caracteres de control (saltos de línea, tabuladores…).
    #[error("contiene caracteres de control")]
    ControlCharacters,
    /// Demasiado corto.
    #[error("demasiado corto: mínimo {min}, tiene {actual}")]
    TooShort {
        /// Mínimo en unidades UTF-16.
        min: usize,
        /// Longitud actual.
        actual: usize,
    },
    /// Demasiado largo.
    #[error("demasiado largo: máximo {max}, tiene {actual}")]
    TooLong {
        /// Máximo en unidades UTF-16.
        max: usize,
        /// Longitud actual.
        actual: usize,
    },
    /// No es una URL absoluta válida.
    #[error("no es una URL válida")]
    InvalidUrl,
    /// Esquema distinto de `http`/`https`.
    #[error("solo se admiten URL http:// o https://")]
    UnsupportedScheme,
    /// La URL incluye usuario o contraseña.
    #[error("la URL no puede incluir usuario ni contraseña")]
    CredentialsInUrl,
    /// URL `http://` sin cifrar (aviso: se recomienda `https://`).
    #[error("URL sin cifrar: mejor https://")]
    InsecureUrl,
    /// Clave de asset con espacios.
    #[error("una clave de asset no puede contener espacios")]
    InvalidAssetKey,
    /// Clave de asset con mayúsculas: las del Developer Portal van en minúsculas (aviso).
    #[error("las claves de asset van en minúsculas")]
    AssetKeyUppercase,
    /// Marca de tiempo fuera del rango admitido.
    #[error("marca de tiempo fuera de rango ({min}–{max} ms)")]
    TimestampOutOfRange {
        /// Mínimo en ms.
        min: u64,
        /// Máximo en ms.
        max: u64,
    },
    /// `end` no es posterior a `start`.
    #[error("el fin debe ser posterior al inicio")]
    EndNotAfterStart,
    /// Grupo con 0 miembros actuales.
    #[error("el grupo debe tener al menos 1 miembro")]
    PartyCurrentZero,
    /// Grupo con más miembros que el máximo.
    #[error("el máximo del grupo es menor que los miembros actuales")]
    PartyMaxBelowCurrent,
    /// Tamaño de grupo demasiado grande.
    #[error("el tamaño del grupo no puede superar {max}")]
    PartySizeTooLarge {
        /// Máximo admitido.
        max: u32,
    },
    /// Más botones de los admitidos.
    #[error("como máximo {max} botones (hay {actual})")]
    TooManyButtons {
        /// Máximo.
        max: usize,
        /// Botones actuales.
        actual: usize,
    },
    /// `status_display_type` apunta a un campo que no se envía (aviso).
    #[error("el campo elegido para la lista de miembros no se envía")]
    StatusDisplayFieldMissing,
}

impl IssueKind {
    /// Gravedad de este tipo de incidencia.
    pub const fn severity(self) -> Severity {
        match self {
            Self::EmptyOmitted
            | Self::OrphanOmitted
            | Self::InsecureUrl
            | Self::AssetKeyUppercase
            | Self::StatusDisplayFieldMissing => Severity::Warning,
            _ => Severity::Error,
        }
    }
}

/// Una incidencia de validación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Issue {
    /// Campo afectado.
    pub field: Field,
    /// Qué le pasa.
    pub kind: IssueKind,
}

impl Issue {
    /// Gravedad.
    pub const fn severity(&self) -> Severity {
        self.kind.severity()
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.kind)
    }
}

/// Resultado de validar: la actividad normalizada (si no hay errores) y todas las
/// incidencias, incluidos los avisos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validation {
    activity: Option<ValidatedActivity>,
    issues: Vec<Issue>,
}

impl Validation {
    /// ¿Se puede enviar?
    pub fn is_valid(&self) -> bool {
        self.activity.is_some()
    }

    /// La actividad lista para enviar, si no hay errores.
    pub fn activity(&self) -> Option<&ValidatedActivity> {
        self.activity.as_ref()
    }

    /// Todas las incidencias, en el orden de los campos.
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Solo los errores.
    pub fn errors(&self) -> impl Iterator<Item = &Issue> {
        self.issues
            .iter()
            .filter(|i| i.severity() == Severity::Error)
    }

    /// Solo los avisos.
    pub fn warnings(&self) -> impl Iterator<Item = &Issue> {
        self.issues
            .iter()
            .filter(|i| i.severity() == Severity::Warning)
    }

    /// La actividad validada o los errores.
    pub fn into_result(self) -> Result<ValidatedActivity, ValidationError> {
        match self.activity {
            Some(activity) => Ok(activity),
            None => Err(ValidationError {
                issues: self
                    .issues
                    .into_iter()
                    .filter(|i| i.severity() == Severity::Error)
                    .collect(),
            }),
        }
    }
}

/// La actividad no se puede enviar.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("actividad no válida: {}", list(.issues))]
pub struct ValidationError {
    /// Errores encontrados (sin avisos).
    pub issues: Vec<Issue>,
}

fn list(issues: &[Issue]) -> String {
    issues
        .iter()
        .map(Issue::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

impl Activity {
    /// Valida y normaliza la actividad (no modifica `self`).
    pub fn validate(&self) -> Validation {
        let mut c = Checker::default();
        let name = self
            .name
            .as_deref()
            .and_then(|n| c.text(Field::Name, n, &limits::NAME, Blank::Omit));
        let details = self
            .details
            .as_ref()
            .and_then(|l| c.line(Field::Details, Field::DetailsUrl, l));
        let state = self
            .state
            .as_ref()
            .and_then(|l| c.line(Field::State, Field::StateUrl, l));
        match self.status_display_type {
            Some(StatusDisplayType::Details) if details.is_none() => {
                c.push(
                    Field::StatusDisplayType,
                    IssueKind::StatusDisplayFieldMissing,
                );
            }
            Some(StatusDisplayType::State) if state.is_none() => {
                c.push(
                    Field::StatusDisplayType,
                    IssueKind::StatusDisplayFieldMissing,
                );
            }
            _ => {}
        }
        let timestamps = self.timestamps.as_ref().and_then(|t| c.timestamps(t));
        let large_image = self
            .large_image
            .as_ref()
            .and_then(|i| c.image_slot(i, [Field::LargeImage, Field::LargeText, Field::LargeUrl]));
        let small_image = self
            .small_image
            .as_ref()
            .and_then(|i| c.image_slot(i, [Field::SmallImage, Field::SmallText, Field::SmallUrl]));
        let party = self.party.as_ref().and_then(|p| c.party(p));
        let buttons = c.buttons(&self.buttons);

        let normalized = Activity {
            kind: self.kind,
            name,
            status_display_type: self.status_display_type,
            details,
            state,
            timestamps,
            large_image,
            small_image,
            party,
            buttons,
        };
        let has_errors = c.issues.iter().any(|i| i.severity() == Severity::Error);
        Validation {
            activity: (!has_errors).then(|| ValidatedActivity::from_normalized(normalized)),
            issues: c.issues,
        }
    }
}

/// Qué hacer con un campo vacío.
#[derive(Clone, Copy)]
enum Blank {
    /// Se omite con un aviso.
    Omit,
    /// Es un error.
    Required,
}

#[derive(Default)]
struct Checker {
    issues: Vec<Issue>,
}

impl Checker {
    fn push(&mut self, field: Field, kind: IssueKind) {
        self.issues.push(Issue { field, kind });
    }

    fn blank<T>(&mut self, field: Field, blank: Blank) -> Option<T> {
        let kind = match blank {
            Blank::Omit => IssueKind::EmptyOmitted,
            Blank::Required => IssueKind::Required,
        };
        self.push(field, kind);
        None
    }

    fn length(&mut self, field: Field, text: &str, range: &RangeInclusive<usize>) -> bool {
        let actual = utf16_len(text);
        if actual < *range.start() {
            self.push(
                field,
                IssueKind::TooShort {
                    min: *range.start(),
                    actual,
                },
            );
            false
        } else if actual > *range.end() {
            self.push(
                field,
                IssueKind::TooLong {
                    max: *range.end(),
                    actual,
                },
            );
            false
        } else {
            true
        }
    }

    fn text(
        &mut self,
        field: Field,
        raw: &str,
        range: &RangeInclusive<usize>,
        blank: Blank,
    ) -> Option<String> {
        let text = raw.trim();
        if text.is_empty() {
            return self.blank(field, blank);
        }
        if text.chars().any(char::is_control) {
            self.push(field, IssueKind::ControlCharacters);
            return None;
        }
        self.length(field, text, range).then(|| text.to_owned())
    }

    fn url(&mut self, field: Field, raw: &str, max: usize, blank: Blank) -> Option<String> {
        let url = raw.trim();
        if url.is_empty() {
            return self.blank(field, blank);
        }
        let actual = utf16_len(url);
        if actual > max {
            self.push(field, IssueKind::TooLong { max, actual });
            return None;
        }
        match check_url(url) {
            Ok(Scheme::Https) => Some(url.to_owned()),
            Ok(Scheme::Http) => {
                self.push(field, IssueKind::InsecureUrl);
                Some(url.to_owned())
            }
            Err(kind) => {
                self.push(field, kind);
                None
            }
        }
    }

    /// `details`/`state` con su URL: si el texto se omite, la URL también.
    fn line(&mut self, text_field: Field, url_field: Field, line: &TextLine) -> Option<TextLine> {
        let url = line.url.as_deref().filter(|u| !u.trim().is_empty());
        if line.text.trim().is_empty() {
            self.push(text_field, IssueKind::EmptyOmitted);
            if url.is_some() {
                self.push(url_field, IssueKind::OrphanOmitted);
            }
            return None;
        }
        let text = self.text(text_field, &line.text, &limits::TEXT, Blank::Omit);
        let url = url.and_then(|u| self.url(url_field, u, limits::LINK_URL_MAX, Blank::Omit));
        Some(TextLine { text: text?, url })
    }

    /// Imagen (clave o URL) con su texto y su URL: si la imagen se omite, lo demás también.
    fn image_slot(&mut self, image: &ActivityImage, fields: [Field; 3]) -> Option<ActivityImage> {
        let [image_field, text_field, url_field] = fields;
        let text = image.text.as_deref().filter(|t| !t.trim().is_empty());
        let url = image.url.as_deref().filter(|u| !u.trim().is_empty());
        if image.image.trim().is_empty() {
            self.push(image_field, IssueKind::EmptyOmitted);
            if text.is_some() {
                self.push(text_field, IssueKind::OrphanOmitted);
            }
            if url.is_some() {
                self.push(url_field, IssueKind::OrphanOmitted);
            }
            return None;
        }
        let key = self.image(image_field, &image.image);
        let text = text.and_then(|t| self.text(text_field, t, &limits::TEXT, Blank::Omit));
        let url = url.and_then(|u| self.url(url_field, u, limits::LINK_URL_MAX, Blank::Omit));
        Some(ActivityImage {
            image: key?,
            text,
            url,
        })
    }

    /// Clave de asset o URL externa (cualquier valor con forma `esquema:` salvo los
    /// `mp:` del proxy de medios de Discord se trata como URL).
    fn image(&mut self, field: Field, raw: &str) -> Option<String> {
        let value = raw.trim();
        if let Some((scheme, _)) = value.split_once(':')
            && is_scheme(scheme)
            && !scheme.eq_ignore_ascii_case("mp")
        {
            return self.url(field, value, limits::IMAGE_URL_MAX, Blank::Omit);
        }
        if value.chars().any(char::is_control) {
            self.push(field, IssueKind::ControlCharacters);
            return None;
        }
        if value.chars().any(char::is_whitespace) {
            self.push(field, IssueKind::InvalidAssetKey);
            return None;
        }
        if !self.length(field, value, &limits::ASSET_KEY) {
            return None;
        }
        if !value.starts_with("mp:") && value.chars().any(char::is_uppercase) {
            self.push(field, IssueKind::AssetKeyUppercase);
        }
        Some(value.to_owned())
    }

    fn timestamps(&mut self, t: &Timestamps) -> Option<Timestamps> {
        if t.start.is_none() && t.end.is_none() {
            return None;
        }
        let range = limits::TIMESTAMP_MIN_MS..=limits::TIMESTAMP_MAX_MS;
        let mut ok = true;
        for (field, value) in [
            (Field::TimestampStart, t.start),
            (Field::TimestampEnd, t.end),
        ] {
            if let Some(v) = value
                && !range.contains(&v)
            {
                self.push(
                    field,
                    IssueKind::TimestampOutOfRange {
                        min: limits::TIMESTAMP_MIN_MS,
                        max: limits::TIMESTAMP_MAX_MS,
                    },
                );
                ok = false;
            }
        }
        if let (Some(start), Some(end)) = (t.start, t.end)
            && end <= start
        {
            self.push(Field::TimestampEnd, IssueKind::EndNotAfterStart);
            ok = false;
        }
        ok.then_some(*t)
    }

    fn party(&mut self, party: &Party) -> Option<Party> {
        let id = party
            .id
            .as_deref()
            .and_then(|id| self.text(Field::PartyId, id, &limits::TEXT, Blank::Omit));
        let size = party.size.and_then(|size| {
            let kind = if size.current == 0 {
                Some(IssueKind::PartyCurrentZero)
            } else if size.max < size.current {
                Some(IssueKind::PartyMaxBelowCurrent)
            } else if size.max > limits::PARTY_SIZE_MAX {
                Some(IssueKind::PartySizeTooLarge {
                    max: limits::PARTY_SIZE_MAX,
                })
            } else {
                None
            };
            match kind {
                Some(kind) => {
                    self.push(Field::PartySize, kind);
                    None
                }
                None => Some(size),
            }
        });
        (id.is_some() || size.is_some()).then_some(Party { id, size })
    }

    fn buttons(&mut self, buttons: &[Button]) -> Vec<Button> {
        if buttons.len() > limits::BUTTONS_MAX {
            self.push(
                Field::Buttons,
                IssueKind::TooManyButtons {
                    max: limits::BUTTONS_MAX,
                    actual: buttons.len(),
                },
            );
        }
        let mut out = Vec::with_capacity(buttons.len().min(limits::BUTTONS_MAX));
        for (i, button) in buttons.iter().enumerate() {
            if button.label.trim().is_empty() && button.url.trim().is_empty() {
                self.push(Field::Button(i), IssueKind::EmptyOmitted);
                continue;
            }
            let label = self.text(
                Field::ButtonLabel(i),
                &button.label,
                &limits::BUTTON_LABEL,
                Blank::Required,
            );
            let url = self.url(
                Field::ButtonUrl(i),
                &button.url,
                limits::BUTTON_URL_MAX,
                Blank::Required,
            );
            if let (Some(label), Some(url)) = (label, url) {
                out.push(Button { label, url });
            }
        }
        out
    }
}

enum Scheme {
    Http,
    Https,
}

/// `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )` (RFC 3986 §3.1).
fn is_scheme(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Caracteres permitidos en una URI (RFC 3986: *unreserved*, *reserved* y `%`).
fn is_uri_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(c)
}

/// ¿Es una URL `https://` que se puede abrir sin riesgo (mismas reglas estrictas que las
/// de la actividad, sin credenciales y de longitud razonable)? La usa `open_external`.
pub fn is_safe_https_url(url: &str) -> bool {
    url.len() <= 2048 && matches!(check_url(url), Ok(Scheme::Https))
}

/// Subconjunto estricto de RFC 3986: `http(s)://host[:puerto][ruta][?consulta][#fragmento]`.
/// Todo lo que acepta es una URI válida para el esquema de Discord.
fn check_url(url: &str) -> Result<Scheme, IssueKind> {
    let Some((scheme, _)) = url.split_once(':').filter(|(s, _)| is_scheme(s)) else {
        return Err(IssueKind::InvalidUrl);
    };
    let scheme = if scheme.eq_ignore_ascii_case("https") {
        Scheme::Https
    } else if scheme.eq_ignore_ascii_case("http") {
        Scheme::Http
    } else {
        return Err(IssueKind::UnsupportedScheme);
    };
    let Some(rest) = url
        .get(url.find(':').map_or(0, |i| i + 1)..)
        .and_then(|r| r.strip_prefix("//"))
    else {
        return Err(IssueKind::InvalidUrl);
    };
    if !rest.chars().all(is_uri_char) || !valid_percent_encoding(rest) {
        return Err(IssueKind::InvalidUrl);
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return Err(IssueKind::CredentialsInUrl);
    }
    if !valid_authority(authority) || tail.contains(['[', ']']) || tail.matches('#').count() > 1 {
        return Err(IssueKind::InvalidUrl);
    }
    Ok(scheme)
}

fn valid_percent_encoding(s: &str) -> bool {
    s.split('%').skip(1).all(|seg| {
        seg.get(..2)
            .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
    })
}

fn valid_authority(authority: &str) -> bool {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((ip, after)) = bracketed.split_once(']') else {
            return false;
        };
        return ip.parse::<Ipv6Addr>().is_ok()
            && (after.is_empty() || after.strip_prefix(':').is_some_and(valid_port));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) => valid_host(host) && valid_port(port),
        None => valid_host(authority),
    }
}

fn valid_port(port: &str) -> bool {
    (1..=5).contains(&port.len())
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|p| p <= 65_535)
}

/// Nombre DNS en ASCII (los dominios internacionales se escriben en punycode) o IPv4.
fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::activity::{ActivityType, PartySize};
    use proptest::prelude::*;

    fn kinds(v: &Validation) -> Vec<(Field, IssueKind)> {
        v.issues().iter().map(|i| (i.field, i.kind)).collect()
    }

    fn details(text: &str) -> Validation {
        Activity {
            details: Some(TextLine::new(text)),
            ..Activity::default()
        }
        .validate()
    }

    fn button_url(url: &str) -> Validation {
        Activity {
            buttons: vec![Button::new("Abrir", url)],
            ..Activity::default()
        }
        .validate()
    }

    #[test]
    fn text_limits_are_measured_in_utf16_after_trimming() {
        assert!(details("ab").is_valid());
        assert!(details(&"x".repeat(128)).is_valid());
        assert_eq!(
            kinds(&details("a")),
            [(Field::Details, IssueKind::TooShort { min: 2, actual: 1 })]
        );
        assert_eq!(
            kinds(&details(&"x".repeat(129))),
            [(
                Field::Details,
                IssueKind::TooLong {
                    max: 128,
                    actual: 129
                }
            )]
        );
        // V07–V09: 64 emoji = 128 unidades ✓, 65 = 130 ✗, 128 «é» (256 bytes) ✓.
        assert!(details(&"😀".repeat(64)).is_valid());
        assert_eq!(
            kinds(&details(&"😀".repeat(65))),
            [(
                Field::Details,
                IssueKind::TooLong {
                    max: 128,
                    actual: 130
                }
            )]
        );
        assert!(details(&"é".repeat(128)).is_valid());
        // Los espacios de los extremos no cuentan ni se envían.
        assert_eq!(
            kinds(&details("  a  ")),
            [(Field::Details, IssueKind::TooShort { min: 2, actual: 1 })]
        );
        let v = details("   ");
        assert!(v.is_valid());
        assert_eq!(kinds(&v), [(Field::Details, IssueKind::EmptyOmitted)]);
        assert_eq!(v.activity().unwrap().activity().details, None);
    }

    #[test]
    fn unicode_mixed_and_rtl_texts_are_accepted() {
        for text in [
            "مرحبا بالعالم",
            "שלום עולם 123",
            "Mezcla: héllo 世界 🎮 שלום",
            "👨‍👩‍👧‍👦 familia",
            "e\u{301}xito con tilde combinada",
        ] {
            assert!(details(text).is_valid(), "{text}");
        }
    }

    #[test]
    fn control_characters_are_rejected() {
        for text in [
            "dos\nlíneas",
            "tab\there",
            "nulo\0",
            "c1\u{85}x",
            "del\u{7f}x",
        ] {
            assert_eq!(
                kinds(&details(text)),
                [(Field::Details, IssueKind::ControlCharacters)],
                "{text:?}"
            );
        }
    }

    #[test]
    fn name_accepts_one_to_128() {
        let name = |n: &str| {
            Activity {
                name: Some(n.into()),
                ..Activity::default()
            }
            .validate()
        };
        assert!(name("X").is_valid());
        assert!(name(&"n".repeat(128)).is_valid());
        assert_eq!(
            kinds(&name(&"n".repeat(129))),
            [(
                Field::Name,
                IssueKind::TooLong {
                    max: 128,
                    actual: 129
                }
            )]
        );
        assert_eq!(kinds(&name(" ")), [(Field::Name, IssueKind::EmptyOmitted)]);
    }

    #[test]
    fn urls_follow_the_strict_rules() {
        for ok in [
            "https://example.com",
            "https://example.com/",
            "HTTPS://Example.COM:8443/ruta/a?b=c&d=%C3%B1#frag",
            "https://sub-dominio.example.co.uk/a/b.png",
            "https://192.168.1.10/x",
            "https://[2001:db8::1]:443/x",
            "https://xn--espaa-rta.es/",
            "https://example.com/a:b@c/(x)!$'*+,;=~",
        ] {
            let v = button_url(ok);
            assert!(v.is_valid(), "{ok}: {:?}", v.issues());
            assert_eq!(v.warnings().count(), 0, "{ok}");
        }
        let insecure = button_url("http://example.com");
        assert!(insecure.is_valid());
        assert_eq!(
            kinds(&insecure),
            [(Field::ButtonUrl(0), IssueKind::InsecureUrl)]
        );
        for (bad, kind) in [
            ("example.com", IssueKind::InvalidUrl),
            ("www.example.com/ruta", IssueKind::InvalidUrl),
            ("https:example.com", IssueKind::InvalidUrl),
            ("https://", IssueKind::InvalidUrl),
            ("https:///ruta", IssueKind::InvalidUrl),
            ("https://exa mple.com", IssueKind::InvalidUrl),
            ("https://example.com/con espacio", IssueKind::InvalidUrl),
            ("https://españa.es", IssueKind::InvalidUrl),
            ("https://example.com/%zz", IssueKind::InvalidUrl),
            ("https://example.com/%4", IssueKind::InvalidUrl),
            ("https://example.com:99999", IssueKind::InvalidUrl),
            ("https://example.com:", IssueKind::InvalidUrl),
            ("https://-example.com", IssueKind::InvalidUrl),
            ("https://example..com", IssueKind::InvalidUrl),
            ("https://[::1", IssueKind::InvalidUrl),
            ("https://[no-ipv6]/", IssueKind::InvalidUrl),
            ("https://example.com/a[1]", IssueKind::InvalidUrl),
            ("https://example.com/#a#b", IssueKind::InvalidUrl),
            ("https://example.com/<script>", IssueKind::InvalidUrl),
            ("https://user:pass@example.com", IssueKind::CredentialsInUrl),
            ("ftp://example.com/archivo", IssueKind::UnsupportedScheme),
            ("javascript:alert(1)", IssueKind::UnsupportedScheme),
            ("mailto:alguien@example.com", IssueKind::UnsupportedScheme),
        ] {
            assert_eq!(
                kinds(&button_url(bad)),
                [(Field::ButtonUrl(0), kind)],
                "{bad}"
            );
        }
    }

    #[test]
    fn safe_https_urls_for_the_browser() {
        assert!(is_safe_https_url(
            "https://discord.com/developers/applications"
        ));
        assert!(!is_safe_https_url("http://example.com"));
        assert!(!is_safe_https_url("https://user:pass@example.com"));
        assert!(!is_safe_https_url("javascript:alert(1)"));
        assert!(!is_safe_https_url("file:///C:/Windows"));
        assert!(!is_safe_https_url(&format!(
            "https://e.com/{}",
            "a".repeat(3000)
        )));
    }

    #[test]
    fn url_length_limits() {
        let url = |len: usize| format!("https://example.com/{}", "a".repeat(len - 20));
        let link = |u: String| {
            Activity {
                details: Some(TextLine::new("Detalles").with_url(u)),
                ..Activity::default()
            }
            .validate()
        };
        assert!(link(url(256)).is_valid());
        assert_eq!(
            kinds(&link(url(257))),
            [(
                Field::DetailsUrl,
                IssueKind::TooLong {
                    max: 256,
                    actual: 257
                }
            )]
        );
        assert!(button_url(&url(512)).is_valid());
        assert_eq!(
            kinds(&button_url(&url(513))),
            [(
                Field::ButtonUrl(0),
                IssueKind::TooLong {
                    max: 512,
                    actual: 513
                }
            )]
        );
    }

    #[test]
    fn images_accept_asset_keys_and_external_urls() {
        let image = |value: &str| {
            Activity {
                large_image: Some(ActivityImage::new(value).with_text("Texto")),
                ..Activity::default()
            }
            .validate()
        };
        let url = |len: usize| format!("https://example.com/{}", "i".repeat(len - 20));
        assert!(image("logo_principal").is_valid());
        assert!(image(&"k".repeat(300)).is_valid());
        assert!(image("mp:attachments/123/456/Imagen.PNG").is_valid());
        assert_eq!(
            kinds(&image(&"k".repeat(301))),
            [(
                Field::LargeImage,
                IssueKind::TooLong {
                    max: 300,
                    actual: 301
                }
            )]
        );
        assert_eq!(
            kinds(&image("Logo")),
            [(Field::LargeImage, IssueKind::AssetKeyUppercase)]
        );
        assert!(image("Logo").is_valid());
        assert_eq!(
            kinds(&image("mi logo")),
            [(Field::LargeImage, IssueKind::InvalidAssetKey)]
        );
        // V20–V22: 256 ✓; 257 falla en Discord aunque el esquema admita 300.
        assert!(image(&url(256)).is_valid());
        assert_eq!(
            kinds(&image(&url(257))),
            [(
                Field::LargeImage,
                IssueKind::TooLong {
                    max: 256,
                    actual: 257
                }
            )]
        );
        assert_eq!(
            kinds(&image("http://example.com/a.gif")),
            [(Field::LargeImage, IssueKind::InsecureUrl)]
        );
        assert_eq!(
            kinds(&image("data:image/png;base64,AAAA")),
            [(Field::LargeImage, IssueKind::UnsupportedScheme)]
        );
    }

    #[test]
    fn orphan_texts_and_urls_are_omitted_with_a_warning() {
        let v = Activity {
            details: Some(TextLine::new("  ").with_url("https://example.com")),
            small_image: Some(
                ActivityImage::new("")
                    .with_text("Sin imagen")
                    .with_url("https://example.com"),
            ),
            ..Activity::default()
        }
        .validate();
        assert!(v.is_valid());
        assert_eq!(
            kinds(&v),
            [
                (Field::Details, IssueKind::EmptyOmitted),
                (Field::DetailsUrl, IssueKind::OrphanOmitted),
                (Field::SmallImage, IssueKind::EmptyOmitted),
                (Field::SmallText, IssueKind::OrphanOmitted),
                (Field::SmallUrl, IssueKind::OrphanOmitted),
            ]
        );
        assert_eq!(v.activity().unwrap().to_json().unwrap(), r#"{"type":0}"#);
    }

    #[test]
    fn buttons_rules() {
        let with = |buttons: Vec<Button>| {
            Activity {
                buttons,
                ..Activity::default()
            }
            .validate()
        };
        let b = |label: &str| Button::new(label, "https://example.com");
        assert!(with(vec![b("Uno"), b("Dos")]).is_valid());
        assert_eq!(
            kinds(&with(vec![b("1"), b("2"), b("3")])),
            [(
                Field::Buttons,
                IssueKind::TooManyButtons { max: 2, actual: 3 }
            )]
        );
        assert!(with(vec![b(&"x".repeat(32))]).is_valid());
        assert_eq!(
            kinds(&with(vec![b(&"x".repeat(33))])),
            [(
                Field::ButtonLabel(0),
                IssueKind::TooLong {
                    max: 32,
                    actual: 33
                }
            )]
        );
        assert_eq!(
            kinds(&with(vec![b(" ")])),
            [(Field::ButtonLabel(0), IssueKind::Required)]
        );
        assert_eq!(
            kinds(&with(vec![Button::new("Sin URL", "")])),
            [(Field::ButtonUrl(0), IssueKind::Required)]
        );
        // Un botón completamente vacío se omite; nunca se envía `buttons: []`.
        let v = with(vec![Button::new(" ", " ")]);
        assert_eq!(kinds(&v), [(Field::Button(0), IssueKind::EmptyOmitted)]);
        assert_eq!(v.activity().unwrap().to_json().unwrap(), r#"{"type":0}"#);
    }

    #[test]
    fn timestamps_rules() {
        let at = |start: Option<u64>, end: Option<u64>| {
            Activity {
                timestamps: Some(Timestamps { start, end }),
                ..Activity::default()
            }
            .validate()
        };
        let now = 1_796_469_777_000;
        assert!(at(Some(now), None).is_valid());
        assert!(at(None, Some(now)).is_valid());
        assert!(at(Some(now), Some(now + 1)).is_valid());
        assert_eq!(
            kinds(&at(Some(now), Some(now))),
            [(Field::TimestampEnd, IssueKind::EndNotAfterStart)]
        );
        assert_eq!(
            kinds(&at(Some(now), Some(now - 1))),
            [(Field::TimestampEnd, IssueKind::EndNotAfterStart)]
        );
        let out = IssueKind::TimestampOutOfRange {
            min: limits::TIMESTAMP_MIN_MS,
            max: limits::TIMESTAMP_MAX_MS,
        };
        // Un valor en segundos (10 cifras) se rechaza: Discord lo reinterpretaría.
        assert_eq!(
            kinds(&at(Some(1_796_469_777), None)),
            [(Field::TimestampStart, out)]
        );
        assert_eq!(
            kinds(&at(None, Some(u64::MAX))),
            [(Field::TimestampEnd, out)]
        );
        assert!(at(Some(limits::TIMESTAMP_MIN_MS), None).is_valid());
        assert!(at(None, Some(limits::TIMESTAMP_MAX_MS)).is_valid());
        let empty = at(None, None);
        assert!(empty.is_valid());
        assert_eq!(empty.activity().unwrap().activity().timestamps, None);
    }

    #[test]
    fn party_rules() {
        let party = |id: Option<&str>, size: Option<(u32, u32)>| {
            Activity {
                party: Some(Party {
                    id: id.map(str::to_owned),
                    size: size.map(|(current, max)| PartySize { current, max }),
                }),
                ..Activity::default()
            }
            .validate()
        };
        assert!(party(Some("grupo"), Some((1, 4))).is_valid());
        assert!(party(None, Some((4, 4))).is_valid());
        assert!(party(Some("ab"), None).is_valid());
        assert_eq!(
            kinds(&party(None, Some((0, 5)))),
            [(Field::PartySize, IssueKind::PartyCurrentZero)]
        );
        assert_eq!(
            kinds(&party(None, Some((2, 1)))),
            [(Field::PartySize, IssueKind::PartyMaxBelowCurrent)]
        );
        assert_eq!(
            kinds(&party(None, Some((1, u32::MAX)))),
            [(
                Field::PartySize,
                IssueKind::PartySizeTooLarge {
                    max: limits::PARTY_SIZE_MAX
                }
            )]
        );
        assert_eq!(
            kinds(&party(Some("a"), None)),
            [(Field::PartyId, IssueKind::TooShort { min: 2, actual: 1 })]
        );
        let empty = party(None, None);
        assert_eq!(empty.activity().unwrap().activity().party, None);
    }

    #[test]
    fn status_display_type_warns_when_its_field_is_missing() {
        let v = Activity {
            status_display_type: Some(StatusDisplayType::State),
            details: Some(TextLine::new("Detalles")),
            ..Activity::default()
        }
        .validate();
        assert!(v.is_valid());
        assert_eq!(
            kinds(&v),
            [(
                Field::StatusDisplayType,
                IssueKind::StatusDisplayFieldMissing
            )]
        );
        let v = Activity {
            status_display_type: Some(StatusDisplayType::Details),
            ..Activity::default()
        }
        .validate();
        assert_eq!(v.warnings().count(), 1);
    }

    #[test]
    fn all_issues_are_reported_and_the_error_lists_only_errors() {
        let v = Activity {
            kind: ActivityType::Competing,
            name: Some(" ".into()),
            details: Some(TextLine::new("a")),
            state: Some(TextLine::new("Estado").with_url("notaurl")),
            buttons: vec![Button::new("", "http://example.com")],
            ..Activity::default()
        }
        .validate();
        assert!(!v.is_valid());
        assert_eq!(v.errors().count(), 3);
        assert_eq!(v.warnings().count(), 2);
        let err = v.into_result().unwrap_err();
        assert_eq!(err.issues.len(), 3);
        assert_eq!(
            err.to_string(),
            "actividad no válida: details: demasiado corto: mínimo 2, tiene 1; \
             state_url: no es una URL válida; buttons[0].label: obligatorio"
        );
    }

    #[test]
    fn field_names_match_the_protocol() {
        assert_eq!(Field::LargeImage.to_string(), "assets.large_image");
        assert_eq!(Field::ButtonUrl(1).to_string(), "buttons[1].url");
        assert_eq!(Field::Button(0).to_string(), "buttons[0]");
        assert_eq!(Field::TimestampEnd.to_string(), "timestamps.end");
    }

    // ── Propiedades ────────────────────────────────────────────────────────────────

    /// Caracteres de todo tipo: ASCII, acentos, CJK, RTL, emoji (2 unidades UTF-16),
    /// marcas combinantes, espacios y controles.
    fn any_char() -> impl Strategy<Value = char> {
        prop_oneof![
            8 => proptest::char::range('a', 'z'),
            2 => prop::sample::select(vec!['É', 'ñ', 'ß', '世', 'ש', 'م', '\u{301}', '·']),
            2 => prop::sample::select(vec!['😀', '🎮', '👍', '𝄞']),
            2 => prop::sample::select(vec![' ', '\u{3000}', '\u{a0}']),
            1 => prop::sample::select(vec!['\n', '\t', '\0', '\u{7f}', '\u{85}']),
        ]
    }

    fn any_text(max_chars: usize) -> impl Strategy<Value = String> {
        prop::collection::vec(any_char(), 0..=max_chars).prop_map(|c| c.into_iter().collect())
    }

    /// URL válidas generadas a partir de la gramática aceptada.
    fn valid_url() -> impl Strategy<Value = String> {
        let label = "[a-z0-9]([a-z0-9-]{0,10}[a-z0-9])?";
        (
            prop::bool::ANY,
            prop::collection::vec(label, 1..4),
            prop::option::of(1u32..=65_535),
            prop::collection::vec("[A-Za-z0-9._~!$&'()*+,;=:@-]{0,8}", 0..4),
            prop::option::of("[A-Za-z0-9=&/?-]{0,12}"),
        )
            .prop_map(|(tls, labels, port, segments, query)| {
                let mut url = format!(
                    "{}://{}",
                    if tls { "https" } else { "http" },
                    labels.join(".")
                );
                if let Some(port) = port {
                    url = format!("{url}:{port}");
                }
                for seg in segments {
                    url.push('/');
                    url.push_str(&seg);
                }
                if let Some(q) = query {
                    url.push('?');
                    url.push_str(&q);
                }
                url
            })
    }

    fn any_activity() -> impl Strategy<Value = Activity> {
        let text = || prop::option::of(any_text(140));
        let url = || prop::option::of(prop_oneof![valid_url(), any_text(30)]);
        let image = || {
            prop::option::of(
                (
                    prop_oneof![valid_url(), "[a-z_]{0,10}", any_text(20)],
                    text(),
                    url(),
                )
                    .prop_map(|(image, text, url)| ActivityImage {
                        image,
                        text,
                        url,
                    }),
            )
        };
        let line = || {
            prop::option::of((any_text(140), url()).prop_map(|(text, url)| TextLine { text, url }))
        };
        (
            (
                prop::sample::select(ActivityType::ALL.to_vec()),
                text(),
                prop::option::of(prop::sample::select(StatusDisplayType::ALL.to_vec())),
                line(),
                line(),
            ),
            (
                prop::option::of(
                    (
                        prop::option::of(any::<u64>()),
                        prop::option::of(any::<u64>()),
                    )
                        .prop_map(|(start, end)| Timestamps { start, end }),
                ),
                image(),
                image(),
                prop::option::of(
                    (
                        text(),
                        prop::option::of(
                            (0u32..10, 0u32..10)
                                .prop_map(|(current, max)| PartySize { current, max }),
                        ),
                    )
                        .prop_map(|(id, size)| Party { id, size }),
                ),
                prop::collection::vec(
                    (any_text(40), prop_oneof![valid_url(), any_text(20)])
                        .prop_map(|(label, url)| Button { label, url }),
                    0..4,
                ),
            ),
        )
            .prop_map(
                |(
                    (kind, name, status_display_type, details, state),
                    (timestamps, large_image, small_image, party, buttons),
                )| Activity {
                    kind,
                    name,
                    status_display_type,
                    details,
                    state,
                    timestamps,
                    large_image,
                    small_image,
                    party,
                    buttons,
                },
            )
    }

    fn assert_clean_text(text: &str, range: &RangeInclusive<usize>) {
        assert_eq!(text, text.trim());
        assert!(!text.chars().any(char::is_control));
        assert!(range.contains(&utf16_len(text)), "{text:?}");
    }

    fn assert_clean_url(url: &str, max: usize) {
        assert!(url.len() <= max);
        assert!(check_url(url).is_ok(), "{url}");
    }

    fn no_empty_values(value: &serde_json::Value) -> bool {
        use serde_json::Value;
        match value {
            Value::String(s) => !s.is_empty(),
            Value::Array(items) => !items.is_empty() && items.iter().all(no_empty_values),
            Value::Object(map) => !map.is_empty() && map.values().all(no_empty_values),
            Value::Null => false,
            Value::Bool(_) | Value::Number(_) => true,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        /// Lo que sale validado cumple todos los límites, y nunca hay pánicos.
        #[test]
        fn validated_activities_always_respect_every_limit(activity in any_activity()) {
            let validation = activity.validate();
            prop_assert_eq!(validation.is_valid(), validation.errors().count() == 0);
            let Some(valid) = validation.activity() else { return Ok(()); };
            let a = valid.activity();
            if let Some(name) = &a.name { assert_clean_text(name, &limits::NAME); }
            for line in [&a.details, &a.state].into_iter().flatten() {
                assert_clean_text(&line.text, &limits::TEXT);
                if let Some(url) = &line.url { assert_clean_url(url, limits::LINK_URL_MAX); }
            }
            for image in [&a.large_image, &a.small_image].into_iter().flatten() {
                let is_url = image
                    .image
                    .split_once(':')
                    .is_some_and(|(s, _)| is_scheme(s) && !s.eq_ignore_ascii_case("mp"));
                if is_url {
                    assert_clean_url(&image.image, limits::IMAGE_URL_MAX);
                } else {
                    assert_clean_text(&image.image, &limits::ASSET_KEY);
                }
                if let Some(text) = &image.text { assert_clean_text(text, &limits::TEXT); }
                if let Some(url) = &image.url { assert_clean_url(url, limits::LINK_URL_MAX); }
            }
            if let Some(t) = a.timestamps {
                prop_assert!(t.start.is_some() || t.end.is_some());
                if let (Some(s), Some(e)) = (t.start, t.end) { prop_assert!(e > s); }
            }
            if let Some(p) = &a.party {
                prop_assert!(p.id.is_some() || p.size.is_some());
                if let Some(id) = &p.id { assert_clean_text(id, &limits::TEXT); }
                if let Some(s) = p.size { prop_assert!(s.current >= 1 && s.max >= s.current); }
            }
            prop_assert!(a.buttons.len() <= limits::BUTTONS_MAX);
            for b in &a.buttons {
                assert_clean_text(&b.label, &limits::BUTTON_LABEL);
                assert_clean_url(&b.url, limits::BUTTON_URL_MAX);
            }
            // El JSON nunca lleva textos, objetos ni arrays vacíos.
            let json = valid.to_json().unwrap();
            let value: serde_json::Value = serde_json::from_str(&json).unwrap();
            prop_assert!(no_empty_values(&value), "{}", json);
            prop_assert_eq!(value["type"].as_u64(), Some(u64::from(a.kind.code())));
        }

        /// Validar lo ya validado no cambia nada (la normalización es idempotente).
        #[test]
        fn normalization_is_idempotent(activity in any_activity()) {
            if let Some(valid) = activity.validate().activity() {
                let again = valid.activity().validate();
                prop_assert_eq!(again.activity(), Some(valid));
            }
        }

        /// Cualquier texto sin controles de 2–128 unidades se acepta y se envía recortado.
        #[test]
        fn any_clean_text_within_limits_is_accepted(
            text in prop::collection::vec(
                prop_oneof![proptest::char::range('a', 'z'), Just('😀'), Just('ש'), Just(' ')],
                0..=70,
            ).prop_map(|c| c.into_iter().collect::<String>())
        ) {
            let trimmed = text.trim();
            let len = utf16_len(trimmed);
            let v = details(&text);
            match len {
                0 => prop_assert_eq!(kinds(&v), vec![(Field::Details, IssueKind::EmptyOmitted)]),
                1 => prop_assert!(!v.is_valid()),
                2..=128 => {
                    let valid = v.activity().unwrap();
                    prop_assert_eq!(valid.activity().details.as_ref().map(|l| l.text.as_str()), Some(trimmed));
                }
                _ => prop_assert!(!v.is_valid()),
            }
        }

        /// Las URL generadas por la gramática se aceptan; con un espacio o un carácter no
        /// ASCII dentro, se rechazan.
        #[test]
        fn generated_urls_are_accepted_and_corrupted_ones_rejected(
            url in valid_url(),
            bad in prop::sample::select(vec![' ', 'ñ', '"', '<', '\\', '{', '|', '^', '`']),
            at in any::<prop::sample::Index>(),
        ) {
            prop_assert!(check_url(&url).is_ok(), "{}", url);
            let cut = url.find("://").unwrap() + 3 + at.index(url.len() - url.find("://").unwrap() - 3);
            let mut corrupted = url.clone();
            corrupted.insert(cut, bad);
            prop_assert!(check_url(&corrupted).is_err(), "{}", corrupted);
        }
    }
}
