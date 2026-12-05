//! Tipos que ve la UI (serializados en camelCase y exportados a TypeScript con la
//! feature `ts`). Solo datos: ninguna lógica de la UI depende de cómo están hechos los
//! tipos internos.

use serde::Serialize;

use crate::config::{Config, State};
use crate::discord::{
    Activity, ActivityType, ClientState, ClientStatus, FatalError, Issue, IssueKind, Severity,
    StatusDisplayType,
};
use crate::engine::automation::Source;
use crate::engine::render::FieldTemplateIssue;
use crate::library::BuiltinStatus;
use crate::preset::{Preset, PresetId};

/// Texto con URL opcional.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LineView {
    /// Texto.
    pub text: String,
    /// URL.
    pub url: Option<String>,
}

/// Imagen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImageView {
    /// Clave de asset o URL.
    pub image: String,
    /// Texto emergente.
    pub text: Option<String>,
    /// URL al pulsar.
    pub url: Option<String>,
}

/// Botón.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ButtonView {
    /// Etiqueta.
    pub label: String,
    /// URL.
    pub url: String,
}

/// Actividad renderizada (vista previa).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ActivityView {
    /// Tipo.
    pub kind: ActivityType,
    /// Nombre.
    pub name: Option<String>,
    /// Campo de la lista de miembros.
    pub status_display: Option<StatusDisplayType>,
    /// Primera línea.
    pub details: Option<LineView>,
    /// Segunda línea.
    pub state: Option<LineView>,
    /// Inicio (ms).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub start: Option<u64>,
    /// Fin (ms).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub end: Option<u64>,
    /// Imagen grande.
    pub large_image: Option<ImageView>,
    /// Imagen pequeña.
    pub small_image: Option<ImageView>,
    /// Grupo `[actual, máximo]`.
    pub party: Option<[u32; 2]>,
    /// Botones.
    pub buttons: Vec<ButtonView>,
}

impl From<&Activity> for ActivityView {
    fn from(a: &Activity) -> Self {
        let line = |l: &crate::discord::TextLine| LineView {
            text: l.text.clone(),
            url: l.url.clone(),
        };
        let image = |i: &crate::discord::ActivityImage| ImageView {
            image: i.image.clone(),
            text: i.text.clone(),
            url: i.url.clone(),
        };
        Self {
            kind: a.kind,
            name: a.name.clone(),
            status_display: a.status_display_type,
            details: a.details.as_ref().map(line),
            state: a.state.as_ref().map(line),
            start: a.timestamps.and_then(|t| t.start),
            end: a.timestamps.and_then(|t| t.end),
            large_image: a.large_image.as_ref().map(image),
            small_image: a.small_image.as_ref().map(image),
            party: a
                .party
                .as_ref()
                .and_then(|p| p.size)
                .map(|s| [s.current, s.max]),
            buttons: a
                .buttons
                .iter()
                .map(|b| ButtonView {
                    label: b.label.clone(),
                    url: b.url.clone(),
                })
                .collect(),
        }
    }
}

/// Incidencia de validación para la UI: `code` + parámetros (la UI la traduce) y el
/// mensaje en español como respaldo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct IssueView {
    /// Campo (nombre del protocolo).
    pub field: String,
    /// Código estable (`tooLong`, `invalidUrl`…).
    pub code: String,
    /// ¿Impide el envío?
    pub error: bool,
    /// Mínimo (si aplica).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub min: Option<u64>,
    /// Máximo (si aplica).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub max: Option<u64>,
    /// Valor actual (si aplica).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub actual: Option<u64>,
    /// Mensaje técnico en español.
    pub message: String,
}

fn n(v: usize) -> Option<u64> {
    u64::try_from(v).ok()
}

impl From<&Issue> for IssueView {
    fn from(issue: &Issue) -> Self {
        let (code, min, max, actual) = match issue.kind {
            IssueKind::EmptyOmitted => ("emptyOmitted", None, None, None),
            IssueKind::OrphanOmitted => ("orphanOmitted", None, None, None),
            IssueKind::Required => ("required", None, None, None),
            IssueKind::ControlCharacters => ("controlCharacters", None, None, None),
            IssueKind::TooShort { min, actual } => ("tooShort", n(min), None, n(actual)),
            IssueKind::TooLong { max, actual } => ("tooLong", None, n(max), n(actual)),
            IssueKind::InvalidUrl => ("invalidUrl", None, None, None),
            IssueKind::UnsupportedScheme => ("unsupportedScheme", None, None, None),
            IssueKind::CredentialsInUrl => ("credentialsInUrl", None, None, None),
            IssueKind::InsecureUrl => ("insecureUrl", None, None, None),
            IssueKind::InvalidAssetKey => ("invalidAssetKey", None, None, None),
            IssueKind::AssetKeyUppercase => ("assetKeyUppercase", None, None, None),
            IssueKind::TimestampOutOfRange { min, max } => {
                ("timestampOutOfRange", Some(min), Some(max), None)
            }
            IssueKind::EndNotAfterStart => ("endNotAfterStart", None, None, None),
            IssueKind::PartyCurrentZero => ("partyCurrentZero", None, None, None),
            IssueKind::PartyMaxBelowCurrent => ("partyMaxBelowCurrent", None, None, None),
            IssueKind::PartySizeTooLarge { max } => {
                ("partySizeTooLarge", None, Some(u64::from(max)), None)
            }
            IssueKind::TooManyButtons { max, actual } => {
                ("tooManyButtons", None, n(max), n(actual))
            }
            IssueKind::StatusDisplayFieldMissing => ("statusDisplayFieldMissing", None, None, None),
        };
        Self {
            field: issue.field.to_string(),
            code: code.to_owned(),
            error: issue.severity() == Severity::Error,
            min,
            max,
            actual,
            message: issue.kind.to_string(),
        }
    }
}

/// Vista previa de una plantilla.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PreviewView {
    /// Actividad renderizada (normalizada si es válida).
    pub activity: ActivityView,
    /// ¿Se puede enviar?
    pub valid: bool,
    /// Incidencias de validación.
    pub issues: Vec<IssueView>,
    /// Incidencias de las plantillas.
    pub template_issues: Vec<FieldTemplateIssue>,
    /// JSON exacto que se enviaría como `activity` (vacío si no es válida).
    pub payload: String,
}

/// Estado de la conexión con Discord.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ConnectionView {
    /// Sin Application ID.
    Idle,
    /// Conectando o esperando para reintentar.
    Connecting {
        /// Milisegundos hasta el siguiente intento.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        retry_in_ms: Option<u64>,
    },
    /// Discord no está abierto.
    DiscordNotFound {
        /// Milisegundos hasta el siguiente intento.
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        retry_in_ms: u64,
    },
    /// Conectado sin presencia.
    Connected,
    /// Presencia confirmada.
    PresenceActive,
    /// Rate limit de Discord.
    RateLimited {
        /// Milisegundos restantes.
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        retry_in_ms: u64,
    },
    /// Application ID rechazado.
    InvalidAppId,
    /// Versión del protocolo no admitida.
    UnsupportedVersion,
}

fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

impl From<&ClientState> for ConnectionView {
    fn from(state: &ClientState) -> Self {
        match state {
            ClientState::Idle => Self::Idle,
            ClientState::Connecting { retry_in } => Self::Connecting {
                retry_in_ms: retry_in.map(millis),
            },
            ClientState::DiscordNotFound { retry_in } => Self::DiscordNotFound {
                retry_in_ms: millis(*retry_in),
            },
            ClientState::Connected { .. } => Self::Connected,
            ClientState::PresenceActive { .. } => Self::PresenceActive,
            ClientState::RateLimited { retry_in } => Self::RateLimited {
                retry_in_ms: millis(*retry_in),
            },
            ClientState::Error(FatalError::InvalidClientId) => Self::InvalidAppId,
            ClientState::Error(FatalError::UnsupportedVersion) => Self::UnsupportedVersion,
        }
    }
}

/// Usuario de Discord conectado (solo en memoria, D-014).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UserView {
    /// Nombre visible.
    pub display_name: String,
    /// Nombre de usuario.
    pub username: String,
    /// URL del avatar (solo si el usuario lo activó en Ajustes).
    pub avatar_url: Option<String>,
}

/// Preset efectivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EffectiveView {
    /// Preset.
    pub id: PresetId,
    /// Origen.
    pub source: Source,
    /// Cuándo se activó (ms).
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub activated_ms: i64,
    /// Incidencias que impiden enviarlo (vacío si se envía).
    pub errors: Vec<IssueView>,
}

/// Estado en vivo (cambia sin que cambien los documentos).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StatusView {
    /// Conexión.
    pub connection: ConnectionView,
    /// Usuario.
    pub user: Option<UserView>,
    /// Último rechazo de Discord (mensaje tal cual).
    pub rejection: Option<String>,
    /// Preset efectivo.
    pub effective: Option<EffectiveView>,
    /// Próximo cambio de la rotación (ms).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub rotation_next_at: Option<i64>,
}

impl StatusView {
    /// Construye la vista a partir del estado del cliente.
    pub fn new(
        status: &ClientStatus,
        show_avatar: bool,
        effective: Option<EffectiveView>,
        rotation_next_at: Option<i64>,
    ) -> Self {
        let user = status.user.as_ref().map(|u| UserView {
            display_name: u.global_name.clone().unwrap_or_else(|| u.username.clone()),
            username: u.username.clone(),
            avatar_url: show_avatar
                .then_some(u.avatar.as_ref())
                .flatten()
                .filter(|h| h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                .filter(|_| u.id.bytes().all(|b| b.is_ascii_digit()))
                .map(|hash| {
                    format!(
                        "https://cdn.discordapp.com/avatars/{}/{hash}.png?size=128",
                        u.id
                    )
                }),
        });
        Self {
            connection: ConnectionView::from(&status.state),
            user,
            rejection: status.rejection.as_ref().map(|r| r.message.clone()),
            effective,
            rotation_next_at,
        }
    }
}

/// Preset con su estado de predeterminado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PresetView {
    /// Preset.
    #[serde(flatten)]
    pub preset: Preset,
    /// Estado frente al predeterminado.
    pub builtin_status: BuiltinStatus,
}

/// Todo lo que la UI necesita al abrirse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Snapshot {
    /// Ajustes.
    pub config: Config,
    /// Estado persistente.
    pub state: State,
    /// Biblioteca en orden.
    pub presets: Vec<PresetView>,
    /// Estado en vivo.
    pub status: StatusView,
    /// ¿Se puede deshacer?
    pub can_undo: bool,
    /// ¿Se puede rehacer?
    pub can_redo: bool,
    /// Carpeta de datos.
    pub data_dir: String,
    /// ¿Modo portable?
    pub portable: bool,
    /// Versión de la app.
    pub version: String,
}

/// Aviso para el usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Toast {
    /// `info`, `success`, `warning` o `error`.
    pub level: ToastLevel,
    /// Mensaje (en español; los avisos que la UI conoce llevan `code`).
    pub message: String,
    /// Código estable para traducir (opcional).
    pub code: Option<String>,
}

/// Nivel de un aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ToastLevel {
    /// Información.
    Info,
    /// Éxito.
    Success,
    /// Advertencia.
    Warning,
    /// Error.
    Error,
}

/// Inicio con Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AutostartView {
    /// Hay una entrada en `HKCU\…\Run`.
    pub enabled: bool,
    /// El usuario la desactivó desde el Administrador de tareas.
    pub disabled_by_user: bool,
    /// La entrada apunta a este ejecutable.
    pub path_matches: bool,
}

/// Datos de la plataforma para la UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AppInfo {
    /// Ventana con Mica (Windows 11).
    pub mica: bool,
    /// Idioma del sistema (`es` o `en`).
    pub system_lang: String,
    /// Inicio con Windows.
    pub autostart: AutostartView,
}

/// Lo que muestra el menú de la bandeja.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayModel {
    /// Favoritos `(id, título)`.
    pub favorites: Vec<(PresetId, String)>,
    /// Recientes que no son favoritos.
    pub recent: Vec<(PresetId, String)>,
    /// ¿En pausa?
    pub paused: bool,
    /// Preset efectivo.
    pub effective: Option<PresetId>,
    /// Título del preset efectivo.
    pub effective_title: Option<String>,
    /// ¿Modo automático?
    pub automatic: bool,
    /// ¿Conectado a Discord con presencia?
    pub active: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::validate::Field;
    use crate::discord::{DiscordUser, Rejection};
    use std::time::Duration;

    #[test]
    fn every_issue_kind_has_a_stable_code() {
        let kinds = [
            IssueKind::EmptyOmitted,
            IssueKind::OrphanOmitted,
            IssueKind::Required,
            IssueKind::ControlCharacters,
            IssueKind::TooShort { min: 2, actual: 1 },
            IssueKind::TooLong {
                max: 128,
                actual: 200,
            },
            IssueKind::InvalidUrl,
            IssueKind::UnsupportedScheme,
            IssueKind::CredentialsInUrl,
            IssueKind::InsecureUrl,
            IssueKind::InvalidAssetKey,
            IssueKind::AssetKeyUppercase,
            IssueKind::TimestampOutOfRange { min: 1, max: 2 },
            IssueKind::EndNotAfterStart,
            IssueKind::PartyCurrentZero,
            IssueKind::PartyMaxBelowCurrent,
            IssueKind::PartySizeTooLarge { max: 9 },
            IssueKind::TooManyButtons { max: 2, actual: 3 },
            IssueKind::StatusDisplayFieldMissing,
        ];
        let mut codes = std::collections::HashSet::new();
        for kind in kinds {
            let view = IssueView::from(&Issue {
                field: Field::ButtonLabel(1),
                kind,
            });
            assert_eq!(view.field, "buttons[1].label");
            assert_eq!(view.error, kind.severity() == Severity::Error);
            assert_ne!(view.message, String::new());
            assert!(codes.insert(view.code));
        }
        let long = IssueView::from(&Issue {
            field: Field::Details,
            kind: IssueKind::TooLong {
                max: 128,
                actual: 200,
            },
        });
        assert_eq!((long.max, long.actual), (Some(128), Some(200)));
    }

    #[test]
    fn connection_states_map_to_views() {
        let s = Duration::from_secs(3);
        let cases = [
            (ClientState::Idle, ConnectionView::Idle),
            (
                ClientState::Connecting { retry_in: None },
                ConnectionView::Connecting { retry_in_ms: None },
            ),
            (
                ClientState::Connecting { retry_in: Some(s) },
                ConnectionView::Connecting {
                    retry_in_ms: Some(3000),
                },
            ),
            (
                ClientState::DiscordNotFound { retry_in: s },
                ConnectionView::DiscordNotFound { retry_in_ms: 3000 },
            ),
            (
                ClientState::Connected { pipe: 1 },
                ConnectionView::Connected,
            ),
            (
                ClientState::PresenceActive { pipe: 0 },
                ConnectionView::PresenceActive,
            ),
            (
                ClientState::RateLimited { retry_in: s },
                ConnectionView::RateLimited { retry_in_ms: 3000 },
            ),
            (
                ClientState::Error(FatalError::InvalidClientId),
                ConnectionView::InvalidAppId,
            ),
            (
                ClientState::Error(FatalError::UnsupportedVersion),
                ConnectionView::UnsupportedVersion,
            ),
        ];
        for (state, view) in cases {
            assert_eq!(ConnectionView::from(&state), view);
        }
    }

    #[test]
    fn avatar_only_when_enabled_and_well_formed() {
        let status = ClientStatus {
            user: Some(DiscordUser {
                id: "123".into(),
                username: "ana".into(),
                global_name: None,
                avatar: Some("abc_1".into()),
            }),
            rejection: Some(Rejection {
                code: 4000,
                message: "mal".into(),
            }),
            ..ClientStatus::default()
        };
        let off = StatusView::new(&status, false, None, None);
        let user = off.user.unwrap();
        assert_eq!((user.display_name.as_str(), user.avatar_url), ("ana", None));
        assert_eq!(off.rejection.as_deref(), Some("mal"));
        let on = StatusView::new(&status, true, None, Some(5));
        assert_eq!(
            on.user.unwrap().avatar_url.as_deref(),
            Some("https://cdn.discordapp.com/avatars/123/abc_1.png?size=128")
        );
        let mut bad = status.clone();
        if let Some(u) = bad.user.as_mut() {
            u.avatar = Some("../x".into());
        }
        assert!(
            StatusView::new(&bad, true, None, None)
                .user
                .unwrap()
                .avatar_url
                .is_none()
        );
    }

    #[test]
    fn activity_view_copies_everything() {
        let builtin = &crate::builtin::builtins()[0];
        let ctx = crate::template::TemplateContext {
            now: crate::time::LocalInstant::new(0, &crate::time::FixedOffset(0)),
            activated_ms: 1_000,
            preset: "x",
            counter: 0,
            seed: 0,
            lang: crate::template::Lang::Es,
        };
        let mut template = builtin.activity.clone();
        template.small_image = crate::preset::Field::on(crate::preset::ImageTemplate {
            image: "small".into(),
            text: crate::preset::Field::on("t".into()),
            url: crate::preset::Field::on("https://example.com".into()),
        });
        template.party =
            crate::preset::Field::on(crate::preset::PartyTemplate { current: 1, max: 3 });
        for b in &mut template.buttons {
            b.enabled = true;
        }
        let rendered = crate::engine::render::render_activity(&template, &ctx, None);
        let view = ActivityView::from(&rendered.activity);
        assert_eq!(view.name.as_deref(), Some("Claude Code"));
        assert_eq!(view.start, Some(1_000));
        assert_eq!(view.party, Some([1, 3]));
        assert_eq!(
            view.small_image.unwrap().url.as_deref(),
            Some("https://example.com")
        );
        assert_eq!(view.buttons.len(), template.buttons.len());
    }
}
