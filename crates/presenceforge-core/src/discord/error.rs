//! Errores del cliente de Discord.

use std::io;

use thiserror::Error;

use super::frame::FrameError;
use super::protocol::ProtocolError;

/// Error que detiene los reintentos hasta que cambie la configuración (D-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum FatalError {
    /// Discord rechazó el Application ID (`CLOSE 4000` o error 4007).
    #[error("Discord rechazó el Application ID")]
    InvalidClientId,
    /// Discord no admite la versión del protocolo (`CLOSE 4004`).
    #[error("Discord no admite la versión del protocolo")]
    UnsupportedVersion,
}

/// No hay un runtime de `tokio` en el hilo que intenta arrancar el cliente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("el cliente de Discord necesita un runtime de tokio")]
pub struct NoRuntime;

/// Fallo de una conexión abierta: provoca una reconexión con backoff.
#[derive(Debug, Error)]
pub(crate) enum ConnectionError {
    #[error("Discord cerró la conexión")]
    Eof,
    #[error("error de E/S: {0}")]
    Io(#[from] io::Error),
    #[error("frame inválido: {0}")]
    Frame(#[from] FrameError),
    #[error("protocolo: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("Discord no respondió a tiempo")]
    Timeout,
}
