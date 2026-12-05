//! Mensajes RPC sobre el IPC: el handshake, el único comando que se envía
//! (`SET_ACTIVITY`) y la interpretación tolerante de lo que responde Discord.
//!
//! Hechos del protocolo y códigos: `docs/RESEARCH.md` §2, §3 y §9; tratamiento del
//! límite de frecuencia: `docs/DECISIONS.md` D-007.

use std::fmt;
use std::str::FromStr;

use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

use super::activity::{ValidatedActivity, WireActivity};

/// Versión del protocolo RPC que se anuncia en el handshake.
pub const RPC_VERSION: u32 = 1;

/// El único comando RPC que PresenceForge envía jamás.
pub const SET_ACTIVITY: &str = "SET_ACTIVITY";

/// Códigos numéricos de Discord que el cliente interpreta.
pub mod codes {
    /// Error RPC: payload inválido (validación del esquema de `SET_ACTIVITY`).
    pub const ERROR_INVALID_PAYLOAD: i64 = 4000;
    /// Error RPC: Application ID inválido.
    pub const ERROR_INVALID_CLIENT_ID: i64 = 4007;
    /// Error RPC de límite de frecuencia que cita la especificación. No es oficial
    /// (D-007), pero contemplarlo es inofensivo.
    pub const ERROR_RATE_LIMITED: i64 = 5011;
    /// Cierre: Application ID inválido.
    pub const CLOSE_INVALID_CLIENT_ID: i64 = 4000;
    /// Cierre: límite de frecuencia (el único código oficial de rate limit).
    pub const CLOSE_RATE_LIMITED: i64 = 4002;
    /// Cierre: versión del protocolo no admitida.
    pub const CLOSE_INVALID_VERSION: i64 = 4004;
}

/// Application ID del Developer Portal (un *snowflake* de Discord).
///
/// Solo se construye validando: dígitos ASCII, sin cero inicial, 17–20 cifras y que
/// quepa en 64 bits. Así un ID con erratas nunca llega a abrir una conexión.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ApplicationId(u64);

impl ApplicationId {
    /// Mínimo de cifras de un snowflake actual.
    pub const MIN_DIGITS: usize = 17;
    /// Máximo de cifras que caben en un `u64`.
    pub const MAX_DIGITS: usize = 20;

    /// Valida un ID escrito por el usuario (se ignoran los espacios de los extremos).
    pub fn parse(input: &str) -> Result<Self, InvalidApplicationId> {
        let digits = input.trim();
        if digits.is_empty() {
            return Err(InvalidApplicationId::Empty);
        }
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(InvalidApplicationId::NotNumeric);
        }
        if digits.starts_with('0') {
            return Err(InvalidApplicationId::LeadingZero);
        }
        if !(Self::MIN_DIGITS..=Self::MAX_DIGITS).contains(&digits.len()) {
            return Err(InvalidApplicationId::Length { len: digits.len() });
        }
        digits
            .parse::<u64>()
            .map(Self)
            .map_err(|_| InvalidApplicationId::OutOfRange)
    }

    /// Valor numérico.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl FromStr for ApplicationId {
    type Err = InvalidApplicationId;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for ApplicationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Debug for ApplicationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ApplicationId({})", self.0)
    }
}

/// Motivo por el que un texto no es un Application ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InvalidApplicationId {
    /// No se escribió nada.
    #[error("el Application ID está vacío")]
    Empty,
    /// Hay caracteres que no son dígitos.
    #[error("el Application ID solo puede contener dígitos")]
    NotNumeric,
    /// Empieza por cero (ningún snowflake lo hace).
    #[error("el Application ID no puede empezar por 0")]
    LeadingZero,
    /// Número de cifras fuera de 17–20.
    #[error("el Application ID tiene {len} cifras; deben ser entre 17 y 20")]
    Length {
        /// Cifras escritas.
        len: usize,
    },
    /// No cabe en 64 bits.
    #[error("el Application ID es demasiado grande")]
    OutOfRange,
}

/// Errores al construir o interpretar mensajes del protocolo.
#[derive(Debug, Error)]
pub enum ProtocolError {
    /// No se pudo serializar un mensaje propio (no ocurre con los tipos de este módulo).
    #[error("no se pudo serializar el mensaje: {0}")]
    Serialize(#[source] serde_json::Error),
    /// Discord envió un cuerpo que no es JSON.
    #[error("Discord envió un mensaje que no es JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
}

#[derive(Serialize)]
struct Handshake {
    v: u32,
    client_id: String,
}

/// Cuerpo del handshake: `{"v":1,"client_id":"<id>"}`.
pub fn handshake_payload(client_id: ApplicationId) -> Result<Vec<u8>, ProtocolError> {
    serde_json::to_vec(&Handshake {
        v: RPC_VERSION,
        client_id: client_id.to_string(),
    })
    .map_err(ProtocolError::Serialize)
}

#[derive(Serialize)]
struct SetActivityCommand<'a> {
    cmd: &'static str,
    args: SetActivityArgs<'a>,
    nonce: &'a str,
}

#[derive(Serialize)]
struct SetActivityArgs<'a> {
    pid: u32,
    /// `None` se serializa como `null`, que limpia la presencia (V58).
    activity: Option<WireActivity<'a>>,
}

/// Cuerpo de `SET_ACTIVITY`. Con `activity = None` limpia la presencia.
///
/// Solo admite actividades validadas: no hay forma de enviar algo sin pasar por
/// [`super::activity::Activity::validate`].
pub fn set_activity_payload(
    pid: u32,
    nonce: &str,
    activity: Option<&ValidatedActivity>,
) -> Result<Vec<u8>, ProtocolError> {
    serde_json::to_vec(&SetActivityCommand {
        cmd: SET_ACTIVITY,
        args: SetActivityArgs {
            pid,
            activity: activity.map(ValidatedActivity::wire),
        },
        nonce,
    })
    .map_err(ProtocolError::Serialize)
}

/// Usuario de Discord recibido en `READY`.
///
/// Son datos personales: viven solo en memoria (D-014) y su `Debug` no los muestra,
/// para que nunca acaben en un log.
#[derive(Clone, PartialEq, Eq)]
pub struct DiscordUser {
    /// Snowflake del usuario.
    pub id: String,
    /// Nombre de usuario único.
    pub username: String,
    /// Nombre visible, si lo tiene.
    pub global_name: Option<String>,
    /// Hash del avatar, si lo tiene.
    pub avatar: Option<String>,
}

impl DiscordUser {
    fn from_value(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            id: text("id")?,
            username: text("username")?,
            global_name: text("global_name"),
            avatar: text("avatar"),
        })
    }
}

impl fmt::Debug for DiscordUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscordUser").finish_non_exhaustive()
    }
}

/// Mensaje RPC recibido (opcode `FRAME`), ya clasificado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// `DISPATCH`/`READY`: el handshake se completó.
    Ready {
        /// Usuario conectado, si el mensaje lo trae completo.
        user: Option<DiscordUser>,
    },
    /// Respuesta correcta a un comando propio.
    Response {
        /// Comando al que responde.
        cmd: String,
        /// Nonce del comando.
        nonce: String,
    },
    /// `evt: "ERROR"`, con o sin nonce.
    Error {
        /// Nonce del comando que falló, si lo hay.
        nonce: Option<String>,
        /// Código numérico (0 si no viene).
        code: i64,
        /// Mensaje de Discord tal cual (se muestra en el visor técnico, D-009).
        message: String,
    },
    /// Cualquier otro mensaje: se ignora.
    Other,
}

/// Interpreta el cuerpo de un frame `FRAME` sin exigir más campos de los necesarios
/// (las respuestas pueden variar: RESEARCH §9 bis, 04/05/2026).
pub fn parse_incoming(payload: &[u8]) -> Result<Incoming, ProtocolError> {
    let message: Value = serde_json::from_slice(payload).map_err(ProtocolError::InvalidJson)?;
    let text = |key: &str| message.get(key).and_then(Value::as_str);
    let data = message.get("data").unwrap_or(&Value::Null);

    if text("evt") == Some("ERROR") {
        return Ok(Incoming::Error {
            nonce: text("nonce").map(str::to_owned),
            code: data.get("code").and_then(Value::as_i64).unwrap_or(0),
            message: data
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        });
    }
    match (text("cmd"), text("evt"), text("nonce")) {
        (Some("DISPATCH"), Some("READY"), _) => Ok(Incoming::Ready {
            user: data.get("user").and_then(DiscordUser::from_value),
        }),
        (Some("DISPATCH"), _, _) => Ok(Incoming::Other),
        (Some(cmd), _, Some(nonce)) => Ok(Incoming::Response {
            cmd: cmd.to_owned(),
            nonce: nonce.to_owned(),
        }),
        _ => Ok(Incoming::Other),
    }
}

/// Motivo de un frame `CLOSE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseReason {
    /// Código, si el cuerpo lo trae.
    pub code: Option<i64>,
    /// Mensaje, vacío si no viene.
    pub message: String,
}

/// Qué significa un cierre para el cliente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseKind {
    /// Límite de frecuencia: esperar con backoff antes de reconectar.
    RateLimited,
    /// Application ID rechazado: no reintentar hasta que cambie.
    InvalidClientId,
    /// Versión del protocolo rechazada: no reintentar.
    UnsupportedVersion,
    /// Cualquier otro cierre: reconectar con backoff.
    Other,
}

impl CloseReason {
    /// Interpreta el cuerpo de un `CLOSE`. Nunca falla: un cuerpo ilegible sigue siendo un
    /// cierre.
    pub fn parse(payload: &[u8]) -> Self {
        let value: Value = serde_json::from_slice(payload).unwrap_or(Value::Null);
        Self {
            code: value.get("code").and_then(Value::as_i64),
            message: value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }

    /// Clasifica el cierre (D-007, D-012).
    pub fn kind(&self) -> CloseKind {
        match self.code {
            Some(codes::CLOSE_RATE_LIMITED) => CloseKind::RateLimited,
            _ if mentions_rate_limit(&self.message) => CloseKind::RateLimited,
            Some(codes::CLOSE_INVALID_CLIENT_ID) => CloseKind::InvalidClientId,
            Some(codes::CLOSE_INVALID_VERSION) => CloseKind::UnsupportedVersion,
            _ => CloseKind::Other,
        }
    }
}

/// ¿Es un error RPC de límite de frecuencia? (D-007: código 5011 o un mensaje que lo
/// diga).
pub fn is_rate_limit_error(code: i64, message: &str) -> bool {
    code == codes::ERROR_RATE_LIMITED || mentions_rate_limit(message)
}

fn mentions_rate_limit(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("rate limit") || lower.contains("ratelimit") || lower.contains("rate_limit")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::activity::{Activity, ActivityType, TextLine};

    fn id() -> ApplicationId {
        ApplicationId::parse("1234567890123456789").unwrap()
    }

    #[test]
    fn application_id_accepts_snowflakes() {
        assert_eq!(
            ApplicationId::parse(" 1234567890123456789 ").unwrap().get(),
            1_234_567_890_123_456_789
        );
        assert!(ApplicationId::parse("12345678901234567").is_ok()); // 17 cifras
        assert!(ApplicationId::parse("18446744073709551615").is_ok()); // u64::MAX
        assert_eq!("1234567890123456789".parse::<ApplicationId>(), Ok(id()));
        assert_eq!(id().to_string(), "1234567890123456789");
        assert_eq!(format!("{:?}", id()), "ApplicationId(1234567890123456789)");
    }

    #[test]
    fn application_id_rejects_typos() {
        use InvalidApplicationId as E;
        assert_eq!(ApplicationId::parse("   "), Err(E::Empty));
        assert_eq!(
            ApplicationId::parse("12345678901234567a"),
            Err(E::NotNumeric)
        );
        assert_eq!(
            ApplicationId::parse("-1234567890123456789"),
            Err(E::NotNumeric)
        );
        assert_eq!(ApplicationId::parse("１２３"), Err(E::NotNumeric)); // dígitos de ancho completo
        assert_eq!(
            ApplicationId::parse("0123456789012345678"),
            Err(E::LeadingZero)
        );
        assert_eq!(
            ApplicationId::parse("1234567890123456"),
            Err(E::Length { len: 16 })
        );
        assert_eq!(
            ApplicationId::parse("123456789012345678901"),
            Err(E::Length { len: 21 })
        );
        assert_eq!(
            ApplicationId::parse("18446744073709551616"),
            Err(E::OutOfRange)
        );
    }

    #[test]
    fn handshake_payload_is_exact() {
        let body = handshake_payload(id()).unwrap();
        assert_eq!(body, br#"{"v":1,"client_id":"1234567890123456789"}"#);
    }

    #[test]
    fn set_activity_payload_is_exact_and_null_clears() {
        let activity = Activity {
            kind: ActivityType::Watching,
            details: Some(TextLine::new("Viendo algo")),
            ..Activity::default()
        }
        .validate()
        .into_result()
        .unwrap();
        let set = set_activity_payload(4242, "pf-1-1", Some(&activity)).unwrap();
        assert_eq!(
            String::from_utf8(set).unwrap(),
            r#"{"cmd":"SET_ACTIVITY","args":{"pid":4242,"activity":{"type":3,"details":"Viendo algo"}},"nonce":"pf-1-1"}"#
        );
        let clear = set_activity_payload(4242, "pf-1-2", None).unwrap();
        assert_eq!(
            String::from_utf8(clear).unwrap(),
            r#"{"cmd":"SET_ACTIVITY","args":{"pid":4242,"activity":null},"nonce":"pf-1-2"}"#
        );
    }

    #[test]
    fn ready_is_parsed_with_user_kept_out_of_debug() {
        let ready = br#"{"cmd":"DISPATCH","evt":"READY","data":{"v":1,"config":{"cdn_host":"cdn.example"},
            "user":{"id":"42","username":"alguien","global_name":"Alguien","avatar":null}},"nonce":null}"#;
        let Incoming::Ready { user: Some(user) } = parse_incoming(ready).unwrap() else {
            panic!("READY no reconocido");
        };
        assert_eq!(user.username, "alguien");
        assert_eq!(user.global_name.as_deref(), Some("Alguien"));
        assert_eq!(user.avatar, None);
        assert_eq!(format!("{user:?}"), "DiscordUser { .. }");

        let incomplete = br#"{"cmd":"DISPATCH","evt":"READY","data":{"user":{"id":"42"}}}"#;
        assert_eq!(
            parse_incoming(incomplete).unwrap(),
            Incoming::Ready { user: None }
        );
    }

    #[test]
    fn responses_errors_and_other_messages_are_classified() {
        let ack = br#"{"cmd":"SET_ACTIVITY","data":null,"evt":null,"nonce":"pf-1-3"}"#;
        assert_eq!(
            parse_incoming(ack).unwrap(),
            Incoming::Response {
                cmd: "SET_ACTIVITY".into(),
                nonce: "pf-1-3".into()
            }
        );
        let err = br#"{"cmd":"SET_ACTIVITY","evt":"ERROR","nonce":"pf-1-4","data":{"code":4000,"message":"child \"activity\" fails"}}"#;
        assert_eq!(
            parse_incoming(err).unwrap(),
            Incoming::Error {
                nonce: Some("pf-1-4".into()),
                code: 4000,
                message: "child \"activity\" fails".into()
            }
        );
        let bare_err = br#"{"evt":"ERROR"}"#;
        assert_eq!(
            parse_incoming(bare_err).unwrap(),
            Incoming::Error {
                nonce: None,
                code: 0,
                message: String::new()
            }
        );
        for other in [
            &br#"{"cmd":"DISPATCH","evt":"ACTIVITY_JOIN","data":{}}"#[..],
            br#"{"cmd":"SET_ACTIVITY"}"#,
            br#"{"nonce":7}"#,
            b"[]",
        ] {
            assert_eq!(parse_incoming(other).unwrap(), Incoming::Other);
        }
        assert!(matches!(
            parse_incoming(b"no es json"),
            Err(ProtocolError::InvalidJson(_))
        ));
    }

    #[test]
    fn close_reasons_are_classified() {
        let close = |body: &[u8]| CloseReason::parse(body).kind();
        assert_eq!(
            close(br#"{"code":4000,"message":"Invalid Client ID"}"#),
            CloseKind::InvalidClientId
        );
        assert_eq!(
            close(br#"{"code":4002,"message":"x"}"#),
            CloseKind::RateLimited
        );
        assert_eq!(
            close(br#"{"code":1000,"message":"You are being rate limited."}"#),
            CloseKind::RateLimited
        );
        assert_eq!(close(br#"{"code":4004}"#), CloseKind::UnsupportedVersion);
        assert_eq!(close(br#"{"code":1000}"#), CloseKind::Other);
        assert_eq!(close(b"basura"), CloseKind::Other);
        assert_eq!(
            CloseReason::parse(b""),
            CloseReason {
                code: None,
                message: String::new()
            }
        );
    }

    #[test]
    fn rate_limit_errors_are_detected_by_code_or_message() {
        assert!(is_rate_limit_error(5011, ""));
        assert!(is_rate_limit_error(1000, "Rate Limited"));
        assert!(is_rate_limit_error(0, "ratelimit exceeded"));
        assert!(!is_rate_limit_error(4000, "child \"activity\" fails"));
    }
}
