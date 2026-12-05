//! Modelo de la actividad tal como se envía a Discord, ya renderizada (sin variables de
//! plantilla), y su serialización exacta.
//!
//! La estructura impide por construcción cosas que Discord aceptaría pero que no se ven:
//! un `details_url` sin `details` o un `large_text` sin `large_image` no se pueden
//! representar (`docs/DECISIONS.md` D-009). Los tipos admitidos por RPC son solo 0, 2, 3
//! y 5 y no hay forma de expresar otro. Para enviar algo hay que pasar por
//! [`Activity::validate`], que devuelve una [`ValidatedActivity`].

use serde::{Deserialize, Serialize};

/// Tipo de actividad admitido por `SET_ACTIVITY` (Streaming y Custom no lo están).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ActivityType {
    /// «Jugando a …» (0).
    #[default]
    Playing,
    /// «Escuchando …» (2).
    Listening,
    /// «Viendo …» (3).
    Watching,
    /// «Compitiendo en …» (5).
    Competing,
}

impl ActivityType {
    /// Todos los tipos admitidos.
    pub const ALL: [Self; 4] = [
        Self::Playing,
        Self::Listening,
        Self::Watching,
        Self::Competing,
    ];

    /// Valor del campo `type`.
    pub const fn code(self) -> u8 {
        match self {
            Self::Playing => 0,
            Self::Listening => 2,
            Self::Watching => 3,
            Self::Competing => 5,
        }
    }
}

/// Qué campo sustituye al nombre en la lista de miembros (`status_display_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StatusDisplayType {
    /// El nombre de la actividad (0, lo predeterminado).
    Name,
    /// El campo `state` (1).
    State,
    /// El campo `details` (2).
    Details,
}

impl StatusDisplayType {
    /// Todos los valores admitidos.
    pub const ALL: [Self; 3] = [Self::Name, Self::State, Self::Details];

    /// Valor del campo `status_display_type`.
    pub const fn code(self) -> u8 {
        match self {
            Self::Name => 0,
            Self::State => 1,
            Self::Details => 2,
        }
    }
}

/// Línea de texto (`details` o `state`) con su URL clicable opcional.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextLine {
    /// Texto visible.
    pub text: String,
    /// URL que se abre al pulsar el texto (`details_url` / `state_url`).
    pub url: Option<String>,
}

impl TextLine {
    /// Línea sin URL.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            url: None,
        }
    }

    /// Añade la URL clicable.
    #[must_use]
    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }
}

/// Imagen grande o pequeña: clave de asset o URL externa, con su texto emergente y su
/// URL clicable opcionales.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActivityImage {
    /// Clave de asset del Developer Portal o URL `http(s)://` de una imagen.
    pub image: String,
    /// Texto al pasar el ratón (`large_text` / `small_text`).
    pub text: Option<String>,
    /// URL que se abre al pulsar la imagen (`large_url` / `small_url`).
    pub url: Option<String>,
}

impl ActivityImage {
    /// Imagen sin texto ni URL.
    pub fn new(image: impl Into<String>) -> Self {
        Self {
            image: image.into(),
            text: None,
            url: None,
        }
    }

    /// Añade el texto emergente.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Añade la URL clicable.
    #[must_use]
    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }
}

/// Marcas de tiempo en **milisegundos** Unix (D-010). Solo `start`: tiempo transcurrido;
/// con `end`: cuenta atrás (o barra de progreso en Escuchando y Viendo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Timestamps {
    /// Inicio.
    pub start: Option<u64>,
    /// Fin.
    pub end: Option<u64>,
}

/// Tamaño del grupo: «(actual de máximo)».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartySize {
    /// Miembros actuales (≥ 1).
    pub current: u32,
    /// Máximo (≥ actual).
    pub max: u32,
}

/// Grupo (`party`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Party {
    /// Identificador del grupo.
    pub id: Option<String>,
    /// Tamaño.
    pub size: Option<PartySize>,
}

/// Botón: solo lo ven los demás, nunca quien lo pone (RESEARCH §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// Etiqueta.
    pub label: String,
    /// URL que se abre al pulsarlo.
    pub url: String,
}

impl Button {
    /// Crea un botón.
    pub fn new(label: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            url: url.into(),
        }
    }
}

/// Actividad renderizada (textos finales), todavía sin validar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Activity {
    /// Tipo (`type`).
    pub kind: ActivityType,
    /// Nombre mostrado (`name`); sin él, Discord usa el nombre de la aplicación.
    pub name: Option<String>,
    /// Campo mostrado en la lista de miembros.
    pub status_display_type: Option<StatusDisplayType>,
    /// Primera línea.
    pub details: Option<TextLine>,
    /// Segunda línea.
    pub state: Option<TextLine>,
    /// Tiempo.
    pub timestamps: Option<Timestamps>,
    /// Imagen grande.
    pub large_image: Option<ActivityImage>,
    /// Imagen pequeña.
    pub small_image: Option<ActivityImage>,
    /// Grupo.
    pub party: Option<Party>,
    /// Hasta dos botones.
    pub buttons: Vec<Button>,
}

/// Actividad normalizada (textos recortados, campos vacíos omitidos) y validada.
///
/// Solo se obtiene con [`Activity::validate`]: es la única que el cliente acepta enviar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedActivity(Activity);

impl ValidatedActivity {
    /// Solo la construye la validación.
    pub(crate) fn from_normalized(activity: Activity) -> Self {
        Self(activity)
    }

    /// La actividad normalizada.
    pub fn activity(&self) -> &Activity {
        &self.0
    }

    /// Recupera la actividad normalizada.
    pub fn into_activity(self) -> Activity {
        self.0
    }

    /// El objeto `activity` exactamente como se envía (para el visor técnico de la UI).
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.wire())
    }

    pub(crate) fn wire(&self) -> WireActivity<'_> {
        fn line(l: Option<&TextLine>) -> Option<&str> {
            l.map(|l| l.text.as_str())
        }
        fn link(l: Option<&TextLine>) -> Option<&str> {
            l.and_then(|l| l.url.as_deref())
        }

        let a = &self.0;
        let large = a.large_image.as_ref();
        let small = a.small_image.as_ref();
        WireActivity {
            name: a.name.as_deref(),
            kind: a.kind.code(),
            status_display_type: a.status_display_type.map(StatusDisplayType::code),
            details: line(a.details.as_ref()),
            details_url: link(a.details.as_ref()),
            state: line(a.state.as_ref()),
            state_url: link(a.state.as_ref()),
            timestamps: a
                .timestamps
                .filter(|t| t.start.is_some() || t.end.is_some())
                .map(|t| WireTimestamps {
                    start: t.start,
                    end: t.end,
                }),
            assets: (large.is_some() || small.is_some()).then(|| WireAssets {
                large_image: large.map(|i| i.image.as_str()),
                large_text: large.and_then(|i| i.text.as_deref()),
                large_url: large.and_then(|i| i.url.as_deref()),
                small_image: small.map(|i| i.image.as_str()),
                small_text: small.and_then(|i| i.text.as_deref()),
                small_url: small.and_then(|i| i.url.as_deref()),
            }),
            party: a
                .party
                .as_ref()
                .filter(|p| p.id.is_some() || p.size.is_some())
                .map(|p| WireParty {
                    id: p.id.as_deref(),
                    size: p.size.map(|s| [s.current, s.max]),
                }),
            buttons: a
                .buttons
                .iter()
                .map(|b| WireButton {
                    label: &b.label,
                    url: &b.url,
                })
                .collect(),
        }
    }
}

/// Forma exacta del objeto `activity` en el cable. El orden de los campos es el de la
/// estructura (no depende de las features de `serde_json`), así que los snapshots son
/// estables. Nunca se envían campos vacíos ni un array `buttons` vacío.
#[derive(Serialize)]
pub(crate) struct WireActivity<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    #[serde(rename = "type")]
    kind: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    status_display_type: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details_url: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state_url: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamps: Option<WireTimestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assets: Option<WireAssets<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    party: Option<WireParty<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    buttons: Vec<WireButton<'a>>,
}

#[derive(Serialize)]
struct WireTimestamps {
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<u64>,
}

#[derive(Serialize)]
struct WireAssets<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    large_image: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    large_text: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    large_url: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    small_image: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    small_text: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    small_url: Option<&'a str>,
}

#[derive(Serialize)]
struct WireParty<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<[u32; 2]>,
}

#[derive(Serialize)]
struct WireButton<'a> {
    label: &'a str,
    url: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_codes_are_the_documented_ones() {
        let codes: Vec<u8> = ActivityType::ALL.iter().map(|t| t.code()).collect();
        assert_eq!(codes, [0, 2, 3, 5]);
        let codes: Vec<u8> = StatusDisplayType::ALL.iter().map(|t| t.code()).collect();
        assert_eq!(codes, [0, 1, 2]);
        assert_eq!(ActivityType::default(), ActivityType::Playing);
    }

    #[test]
    fn full_activity_serializes_every_field_in_a_stable_order() {
        let activity = Activity {
            kind: ActivityType::Listening,
            name: Some("Nombre".into()),
            status_display_type: Some(StatusDisplayType::Details),
            details: Some(TextLine::new("Detalles").with_url("https://example.com/d")),
            state: Some(TextLine::new("Estado").with_url("https://example.com/s")),
            timestamps: Some(Timestamps {
                start: Some(1_796_469_777_000),
                end: Some(1_796_473_377_000),
            }),
            large_image: Some(
                ActivityImage::new("https://example.com/l.png")
                    .with_text("Grande")
                    .with_url("https://example.com/l"),
            ),
            small_image: Some(
                ActivityImage::new("small_key")
                    .with_text("Pequeña")
                    .with_url("https://example.com/p"),
            ),
            party: Some(Party {
                id: Some("grupo".into()),
                size: Some(PartySize { current: 1, max: 4 }),
            }),
            buttons: vec![
                Button::new("Uno", "https://example.com/1"),
                Button::new("Dos", "https://example.com/2"),
            ],
        };
        let json = activity
            .validate()
            .into_result()
            .unwrap()
            .to_json()
            .unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"name":"Nombre","type":2,"status_display_type":2,"#,
                r#""details":"Detalles","details_url":"https://example.com/d","#,
                r#""state":"Estado","state_url":"https://example.com/s","#,
                r#""timestamps":{"start":1796469777000,"end":1796473377000},"#,
                r#""assets":{"large_image":"https://example.com/l.png","large_text":"Grande","#,
                r#""large_url":"https://example.com/l","small_image":"small_key","#,
                r#""small_text":"Pequeña","small_url":"https://example.com/p"},"#,
                r#""party":{"id":"grupo","size":[1,4]},"#,
                r#""buttons":[{"label":"Uno","url":"https://example.com/1"},"#,
                r#"{"label":"Dos","url":"https://example.com/2"}]}"#
            )
        );
    }

    #[test]
    fn empty_activity_sends_only_the_type() {
        let json = Activity::default()
            .validate()
            .into_result()
            .unwrap()
            .to_json()
            .unwrap();
        assert_eq!(json, r#"{"type":0}"#);
    }

    #[test]
    fn validated_activity_exposes_the_normalized_activity() {
        let v = Activity {
            details: Some(TextLine::new("  con espacios  ")),
            ..Activity::default()
        }
        .validate()
        .into_result()
        .unwrap();
        assert_eq!(
            v.activity().details.as_ref().map(|l| l.text.as_str()),
            Some("con espacios")
        );
        assert_eq!(v.into_activity().details.unwrap().text, "con espacios");
    }
}
