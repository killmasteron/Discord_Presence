//! Presets: una plantilla de actividad editable (cada campo con su interruptor, textos
//! con variables) más los metadatos de la biblioteca.
//!
//! Lo que se guarda es la **plantilla**; la actividad que se envía sale de renderizarla
//! (`template::render`) y validarla. Por eso aquí solo se comprueban límites
//! estructurales generosos (`Preset::check`): los de Discord dependen del texto ya
//! renderizado.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::discord::backoff::SplitMix64;
use crate::discord::validate::{limits, utf16_len};
use crate::discord::{ActivityType, ApplicationId, StatusDisplayType};

/// Longitud máxima de un texto de plantilla (unidades UTF-16; deja sitio a variables).
pub const TEMPLATE_TEXT_MAX: usize = 256;
/// Longitud máxima de una URL de plantilla.
pub const TEMPLATE_URL_MAX: usize = 512;
/// Longitud máxima del título de un preset en la biblioteca.
pub const TITLE_MAX: usize = 64;
/// Etiquetas por preset.
pub const TAGS_MAX: usize = 10;
/// Longitud máxima de una etiqueta.
pub const TAG_MAX: usize = 24;
/// Duración fija máxima (un año).
pub const FIXED_DURATION_MAX_SECS: u32 = 31_536_000;

/// Duración mínima de [`TimeMode::Progress`]: con «repetir», cada vuelta es un envío
/// automático, así que nunca más de uno cada 30 s (el limitador exige 15 s).
pub const PROGRESS_MIN_SECS: u32 = 30;
/// Duración máxima de [`TimeMode::Progress`] (24 h).
pub const PROGRESS_MAX_SECS: u32 = 86_400;

/// Identificador estable de un preset (`p_` + 16 dígitos hexadecimales).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct PresetId(String);

impl PresetId {
    /// Nuevo identificador aleatorio.
    pub fn generate(rng: &mut SplitMix64) -> Self {
        Self(format!("p_{:016x}", rng.next_u64()))
    }

    /// Texto del identificador.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PresetId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let ok = (1..=64).contains(&value.len())
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if ok {
            Ok(Self(value))
        } else {
            Err(format!("identificador de preset no válido: {value:?}"))
        }
    }
}

impl From<PresetId> for String {
    fn from(id: PresetId) -> Self {
        id.0
    }
}

impl Serialize for PresetId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PresetId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::try_from(raw).map_err(serde::de::Error::custom)
    }
}

impl fmt::Debug for PresetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for PresetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Campo con interruptor: desactivarlo no borra su valor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Field<T> {
    /// ¿Se envía?
    pub enabled: bool,
    /// Valor (se conserva aunque esté desactivado).
    pub value: T,
}

impl<T> Field<T> {
    /// Campo activado.
    pub fn on(value: T) -> Self {
        Self {
            enabled: true,
            value,
        }
    }

    /// Campo desactivado que conserva un valor.
    pub fn off_with(value: T) -> Self {
        Self {
            enabled: false,
            value,
        }
    }

    /// Valor si está activado.
    pub fn get(&self) -> Option<&T> {
        self.enabled.then_some(&self.value)
    }
}

impl<T: Default> Field<T> {
    /// Campo desactivado con el valor por defecto.
    pub fn off() -> Self {
        Self {
            enabled: false,
            value: T::default(),
        }
    }
}

/// Imagen grande o pequeña.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImageTemplate {
    /// Clave de asset o URL `https://`.
    pub image: String,
    /// Texto al pasar el ratón.
    pub text: Field<String>,
    /// URL al pulsar la imagen.
    pub url: Field<String>,
}

/// Tamaño del grupo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PartyTemplate {
    /// Miembros actuales.
    pub current: u32,
    /// Máximo.
    pub max: u32,
}

impl Default for PartyTemplate {
    fn default() -> Self {
        Self { current: 1, max: 4 }
    }
}

/// Botón (Discord no se los muestra a quien los pone, solo a los demás).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ButtonTemplate {
    /// ¿Se envía?
    pub enabled: bool,
    /// Etiqueta.
    pub label: String,
    /// URL.
    pub url: String,
}

/// Qué tiempo muestra la presencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TimeMode {
    /// Sin tiempo.
    #[default]
    None,
    /// Transcurrido desde que se activó el preset.
    SinceActivation,
    /// Transcurrido desde una fecha y hora (ms Unix).
    SinceDate {
        /// Instante de inicio.
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        at_ms: u64,
    },
    /// Cuenta atrás hasta una fecha y hora (ms Unix).
    UntilDate {
        /// Instante final.
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        at_ms: u64,
    },
    /// Cuenta atrás de una duración fija desde la activación.
    FixedDuration {
        /// Segundos.
        seconds: u32,
    },
    /// Hora local: transcurrido desde la medianoche local.
    LocalTime,
    /// Transcurrido que sobrevive a reinicios de la app.
    Persistent,
    /// «Reproduciendo»: inicio y fin, que Discord dibuja como barra de progreso con
    /// Escuchando o Viendo (con otro tipo, cuenta atrás).
    Progress {
        /// Duración total (segundos).
        seconds: u32,
        /// Posición al activar (segundos desde el principio).
        position_secs: u32,
        /// Al terminar, vuelve a empezar.
        repeat: bool,
    },
}

/// Plantilla de actividad: todo lo que el editor permite tocar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ActivityTemplate {
    /// Tipo de actividad.
    pub kind: ActivityType,
    /// Nombre mostrado («Jugando a …»).
    pub name: Field<String>,
    /// Qué se ve en la lista de miembros.
    pub status_display: Field<StatusDisplayType>,
    /// Primera línea.
    pub details: Field<String>,
    /// URL de la primera línea.
    pub details_url: Field<String>,
    /// Segunda línea.
    pub state: Field<String>,
    /// URL de la segunda línea.
    pub state_url: Field<String>,
    /// Imagen grande.
    pub large_image: Field<ImageTemplate>,
    /// Imagen pequeña.
    pub small_image: Field<ImageTemplate>,
    /// Tiempo.
    pub time: TimeMode,
    /// Grupo.
    pub party: Field<PartyTemplate>,
    /// Hasta dos botones.
    pub buttons: Vec<ButtonTemplate>,
}

impl Default for ActivityTemplate {
    fn default() -> Self {
        Self {
            kind: ActivityType::Playing,
            name: Field::off(),
            status_display: Field {
                enabled: false,
                value: StatusDisplayType::Name,
            },
            details: Field::off(),
            details_url: Field::off(),
            state: Field::off(),
            state_url: Field::off(),
            large_image: Field::off(),
            small_image: Field::off(),
            time: TimeMode::None,
            party: Field::off(),
            buttons: Vec::new(),
        }
    }
}

/// Referencia de un preset por defecto: clave estable, revisión y huella del contenido
/// con el que se creó o restableció (para saber si se puede actualizar solo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BuiltinRef {
    /// Clave estable (`claude-code`, `gta-vi`…).
    pub key: String,
    /// Revisión del contenido embebido.
    pub rev: u32,
    /// Huella del contenido de partida (hex).
    pub base: String,
}

/// Un preset de la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Preset {
    /// Identificador.
    pub id: PresetId,
    /// Título en la biblioteca.
    pub title: String,
    /// Etiquetas para buscar.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Favorito (aparece en la bandeja).
    #[serde(default)]
    pub favorite: bool,
    /// Application ID propio (si no, el global).
    #[serde(default)]
    pub app_id: Option<String>,
    /// Si es un preset por defecto.
    #[serde(default)]
    pub builtin: Option<BuiltinRef>,
    /// Plantilla de actividad.
    pub activity: ActivityTemplate,
}

/// Contenido que define a un preset (lo que se compara con el predeterminado).
#[derive(Serialize)]
struct Content<'a> {
    title: &'a str,
    tags: &'a [String],
    activity: &'a ActivityTemplate,
}

/// Huella FNV-1a de 64 bits del contenido (título, etiquetas y plantilla).
pub fn fingerprint(title: &str, tags: &[String], activity: &ActivityTemplate) -> String {
    let bytes = serde_json::to_vec(&Content {
        title,
        tags,
        activity,
    })
    .unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

impl Preset {
    /// Huella del contenido actual.
    pub fn fingerprint(&self) -> String {
        fingerprint(&self.title, &self.tags, &self.activity)
    }

    /// Application ID propio ya validado (vacío = ninguno).
    pub fn app_id(&self) -> Result<Option<ApplicationId>, PresetError> {
        match self.app_id.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(raw) => ApplicationId::parse(raw)
                .map(Some)
                .map_err(|e| PresetError::AppId(e.to_string())),
        }
    }

    /// Límites estructurales (no los de Discord, que dependen del texto renderizado).
    pub fn check(&self) -> Result<(), PresetError> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(PresetError::EmptyTitle);
        }
        text_len("título", title, TITLE_MAX)?;
        if self.tags.len() > TAGS_MAX {
            return Err(PresetError::TooManyTags { max: TAGS_MAX });
        }
        for tag in &self.tags {
            if tag.trim().is_empty() {
                return Err(PresetError::EmptyTag);
            }
            text_len("etiqueta", tag, TAG_MAX)?;
        }
        self.app_id()?;
        self.activity.check()
    }
}

impl ActivityTemplate {
    /// Límites estructurales de la plantilla.
    pub fn check(&self) -> Result<(), PresetError> {
        text_len("nombre", &self.name.value, TEMPLATE_TEXT_MAX)?;
        text_len("details", &self.details.value, TEMPLATE_TEXT_MAX)?;
        text_len("state", &self.state.value, TEMPLATE_TEXT_MAX)?;
        text_len("URL de details", &self.details_url.value, TEMPLATE_URL_MAX)?;
        text_len("URL de state", &self.state_url.value, TEMPLATE_URL_MAX)?;
        for image in [&self.large_image.value, &self.small_image.value] {
            text_len("imagen", &image.image, TEMPLATE_URL_MAX)?;
            text_len("texto de la imagen", &image.text.value, TEMPLATE_TEXT_MAX)?;
            text_len("URL de la imagen", &image.url.value, TEMPLATE_URL_MAX)?;
        }
        if self.buttons.len() > limits::BUTTONS_MAX {
            return Err(PresetError::TooManyButtons {
                max: limits::BUTTONS_MAX,
            });
        }
        for button in &self.buttons {
            text_len("etiqueta del botón", &button.label, TEMPLATE_TEXT_MAX)?;
            text_len("URL del botón", &button.url, TEMPLATE_URL_MAX)?;
        }
        let party = self.party.value;
        if party.current > limits::PARTY_SIZE_MAX || party.max > limits::PARTY_SIZE_MAX {
            return Err(PresetError::PartyTooLarge);
        }
        match self.time {
            TimeMode::SinceDate { at_ms } | TimeMode::UntilDate { at_ms }
                if !(limits::TIMESTAMP_MIN_MS..=limits::TIMESTAMP_MAX_MS).contains(&at_ms) =>
            {
                Err(PresetError::DateOutOfRange)
            }
            TimeMode::FixedDuration { seconds }
                if seconds == 0 || seconds > FIXED_DURATION_MAX_SECS =>
            {
                Err(PresetError::DurationOutOfRange)
            }
            TimeMode::Progress {
                seconds,
                position_secs,
                ..
            } if !(PROGRESS_MIN_SECS..=PROGRESS_MAX_SECS).contains(&seconds)
                || position_secs >= seconds =>
            {
                Err(PresetError::DurationOutOfRange)
            }
            _ => Ok(()),
        }
    }
}

fn text_len(field: &'static str, text: &str, max: usize) -> Result<(), PresetError> {
    if utf16_len(text) > max {
        return Err(PresetError::TooLong { field, max });
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(PresetError::ControlCharacters { field });
    }
    Ok(())
}

/// Preset con datos imposibles.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PresetError {
    /// Sin título.
    #[error("el preset necesita un título")]
    EmptyTitle,
    /// Etiqueta vacía.
    #[error("hay una etiqueta vacía")]
    EmptyTag,
    /// Demasiadas etiquetas.
    #[error("como máximo {max} etiquetas")]
    TooManyTags {
        /// Máximo.
        max: usize,
    },
    /// Texto demasiado largo.
    #[error("el campo «{field}» admite como máximo {max} caracteres")]
    TooLong {
        /// Campo.
        field: &'static str,
        /// Máximo.
        max: usize,
    },
    /// Caracteres de control.
    #[error("el campo «{field}» contiene caracteres de control")]
    ControlCharacters {
        /// Campo.
        field: &'static str,
    },
    /// Application ID mal escrito.
    #[error("Application ID no válido: {0}")]
    AppId(String),
    /// Más de dos botones.
    #[error("como máximo {max} botones")]
    TooManyButtons {
        /// Máximo.
        max: usize,
    },
    /// Grupo demasiado grande.
    #[error("el tamaño del grupo es demasiado grande")]
    PartyTooLarge,
    /// Fecha imposible.
    #[error("la fecha está fuera del rango admitido")]
    DateOutOfRange,
    /// Duración imposible.
    #[error("la duración debe estar entre 1 segundo y 1 año")]
    DurationOutOfRange,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset() -> Preset {
        Preset {
            id: PresetId::generate(&mut SplitMix64::new(1)),
            title: "Mi preset".into(),
            tags: vec!["trabajo".into()],
            favorite: false,
            app_id: None,
            builtin: None,
            activity: ActivityTemplate::default(),
        }
    }

    #[test]
    fn ids_are_generated_and_validated() {
        let mut rng = SplitMix64::new(9);
        let a = PresetId::generate(&mut rng);
        let b = PresetId::generate(&mut rng);
        assert_ne!(a, b);
        assert!(a.as_str().starts_with("p_") && a.as_str().len() == 18);
        assert!(PresetId::try_from("p_1".to_owned()).is_ok());
        assert!(PresetId::try_from(String::new()).is_err());
        assert!(PresetId::try_from("a b".to_owned()).is_err());
        assert_eq!(format!("{a}"), format!("{a:?}"));
    }

    #[test]
    fn serde_uses_camel_case_and_tagged_time() {
        let mut p = preset();
        p.activity.time = TimeMode::SinceDate {
            at_ms: 1_796_469_777_000,
        };
        p.app_id = Some("1234567890123456789".into());
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["appId"], "1234567890123456789");
        assert_eq!(json["activity"]["time"]["kind"], "sinceDate");
        assert_eq!(json["activity"]["time"]["atMs"], 1_796_469_777_000_u64);
        assert_eq!(json["activity"]["statusDisplay"]["value"], "name");
        assert_eq!(json["activity"]["kind"], "playing");
        let back: Preset = serde_json::from_value(json).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let mut json = serde_json::to_value(preset()).unwrap();
        json["activity"]["extra"] = serde_json::json!(1);
        assert!(serde_json::from_value::<Preset>(json).is_err());
    }

    #[test]
    fn check_enforces_structural_limits() {
        assert_eq!(preset().check(), Ok(()));
        let mut p = preset();
        p.title = "   ".into();
        assert_eq!(p.check(), Err(PresetError::EmptyTitle));
        let mut p = preset();
        p.title = "x".repeat(65);
        assert!(matches!(p.check(), Err(PresetError::TooLong { .. })));
        let mut p = preset();
        p.tags = vec!["a".into(); 11];
        assert!(matches!(p.check(), Err(PresetError::TooManyTags { .. })));
        let mut p = preset();
        p.tags = vec![" ".into()];
        assert_eq!(p.check(), Err(PresetError::EmptyTag));
        let mut p = preset();
        p.app_id = Some("123".into());
        assert!(matches!(p.check(), Err(PresetError::AppId(_))));
        let mut p = preset();
        p.app_id = Some("  ".into());
        assert_eq!(p.app_id(), Ok(None));
        let mut p = preset();
        p.activity.buttons = vec![ButtonTemplate::default(); 3];
        assert!(matches!(p.check(), Err(PresetError::TooManyButtons { .. })));
        let mut p = preset();
        p.activity.details.value = "a\u{7}b".into();
        assert!(matches!(
            p.check(),
            Err(PresetError::ControlCharacters { .. })
        ));
        let mut p = preset();
        p.activity.party.value = PartyTemplate {
            current: 1,
            max: u32::MAX,
        };
        assert_eq!(p.check(), Err(PresetError::PartyTooLarge));
        let mut p = preset();
        p.activity.time = TimeMode::UntilDate { at_ms: 5 };
        assert_eq!(p.check(), Err(PresetError::DateOutOfRange));
        let mut p = preset();
        p.activity.time = TimeMode::Progress {
            seconds: 29,
            position_secs: 0,
            repeat: false,
        };
        assert!(matches!(p.check(), Err(PresetError::DurationOutOfRange)));
        p.activity.time = TimeMode::Progress {
            seconds: 200,
            position_secs: 200,
            repeat: true,
        };
        assert!(matches!(p.check(), Err(PresetError::DurationOutOfRange)));
        p.activity.time = TimeMode::Progress {
            seconds: 200,
            position_secs: 199,
            repeat: true,
        };
        assert!(p.check().is_ok());
        p.activity.time = TimeMode::FixedDuration { seconds: 0 };
        assert_eq!(p.check(), Err(PresetError::DurationOutOfRange));
    }

    #[test]
    fn fingerprint_tracks_content_only() {
        let a = preset();
        let mut b = a.clone();
        b.favorite = true;
        b.app_id = Some("1234567890123456789".into());
        assert_eq!(a.fingerprint(), b.fingerprint());
        b.activity.details = Field::on("Hola".into());
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.fingerprint().len(), 16);
    }

    #[test]
    fn field_helpers() {
        assert_eq!(Field::on(3).get(), Some(&3));
        assert_eq!(Field::<u8>::off().get(), None);
    }
}
