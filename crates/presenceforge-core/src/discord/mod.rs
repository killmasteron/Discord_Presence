//! Cliente IPC de Discord: **solo** `SET_ACTIVITY` por el pipe local oficial.
//!
//! Capas (de abajo arriba, `docs/ARCHITECTURE.md` §4):
//!
//! - [`frame`]: cabecera `opcode u32 LE + longitud u32 LE` y decodificador incremental.
//! - [`protocol`]: handshake, `SET_ACTIVITY`, lectura de `READY`/`ERROR`/`CLOSE`.
//! - [`activity`] y [`validate`]: modelo de actividad, validación (D-009) y JSON exacto.
//! - [`limiter`] y [`backoff`]: frecuencia de envíos (D-008) y reconexión.
//! - [`transport`]: apertura de `discord-ipc-0..9`, genérica para poder simularla.
//! - [`client`]: el actor que reconcilia la presencia deseada con la enviada.

pub mod activity;
pub mod backoff;
pub mod client;
pub mod error;
pub mod frame;
pub mod limiter;
pub mod protocol;
pub mod transport;
pub mod validate;

use std::time::Duration;

use tokio::time::Instant;

pub use activity::{
    Activity, ActivityImage, ActivityType, Button, Party, PartySize, StatusDisplayType, TextLine,
    Timestamps, ValidatedActivity,
};
pub use backoff::BackoffConfig;
pub use client::{
    ClientConfig, ClientHandle, ClientState, ClientStatus, Desired, DiscordClient, Rejection,
};
pub use error::{FatalError, NoRuntime};
pub use limiter::{LimiterConfig, Priority};
pub use protocol::{ApplicationId, DiscordUser, InvalidApplicationId};
#[cfg(windows)]
pub use transport::NamedPipeConnector;
pub use transport::{Connector, OpenError};
pub use validate::{Issue, IssueKind, Severity, Validation, ValidationError};

/// `t + d` sin desbordar. Todas las duraciones del núcleo están acotadas por
/// [`limiter::MAX_DURATION`], así que el caso de desbordamiento no se da en la práctica;
/// si se diera, se devuelve `t` (el instante más conservador que no entra en pánico).
pub(crate) fn later(t: Instant, d: Duration) -> Instant {
    t.checked_add(d).unwrap_or(t)
}
