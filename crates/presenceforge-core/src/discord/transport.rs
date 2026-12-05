//! Transporte: apertura de los pipes `\\?\pipe\discord-ipc-0` … `9`.
//!
//! El cliente es genérico sobre [`Connector`], de modo que las pruebas usan pipes
//! privados (con otro prefijo) o flujos en memoria y **nunca** tocan el Discord real del
//! equipo. Detalles en `docs/ARCHITECTURE.md` §4.1:
//!
//! - Se abre cada pipe directamente, sin comprobar antes si existe (consultar metadatos
//!   de un pipe puede consumir una instancia).
//! - `ERROR_FILE_NOT_FOUND` → siguiente índice; `ERROR_PIPE_BUSY` → hasta 3 reintentos
//!   cortos sobre el mismo índice y después el siguiente.

use std::future::Future;
use std::io;
use std::ops::RangeInclusive;
#[cfg(windows)]
use std::time::Duration;

use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};

/// Prefijo de los pipes de Discord (Stable, PTB y Canary comparten el espacio de nombres).
pub const DISCORD_PIPE_PREFIX: &str = r"\\?\pipe\discord-ipc-";

/// Índices que se prueban, en orden.
pub const PIPE_INDICES: RangeInclusive<u8> = 0..=9;

/// No se pudo abrir un pipe concreto.
#[derive(Debug, Error)]
pub enum OpenError {
    /// No existe (Discord cerrado o sin ese índice).
    #[error("el pipe no existe")]
    NotFound,
    /// Existe pero todas sus instancias están ocupadas.
    #[error("el pipe está ocupado")]
    Busy,
    /// Cualquier otro error de E/S.
    #[error("error al abrir el pipe: {0}")]
    Io(#[source] io::Error),
}

/// Fuente de conexiones hacia Discord.
pub trait Connector: Send + Sync + 'static {
    /// Flujo bidireccional resultante.
    type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;

    /// Índices a probar, en orden (por defecto 0–9).
    fn indices(&self) -> RangeInclusive<u8> {
        PIPE_INDICES
    }

    /// Abre la conexión de un índice.
    fn open(&self, index: u8) -> impl Future<Output = Result<Self::Stream, OpenError>> + Send;
}

/// Conector de producción: pipes con nombre de Windows.
#[cfg(windows)]
#[derive(Debug, Clone)]
pub struct NamedPipeConnector {
    prefix: String,
}

#[cfg(windows)]
impl NamedPipeConnector {
    /// Código de Windows `ERROR_PIPE_BUSY`.
    const ERROR_PIPE_BUSY: i32 = 231;
    /// Reintentos sobre un pipe ocupado antes de pasar al siguiente índice.
    const BUSY_RETRIES: u32 = 3;
    /// Espera entre reintentos sobre un pipe ocupado.
    const BUSY_WAIT: Duration = Duration::from_millis(50);

    /// Los pipes del cliente de Discord (`\\?\pipe\discord-ipc-N`).
    pub fn discord() -> Self {
        Self::with_prefix(DISCORD_PIPE_PREFIX)
    }

    /// Pipes con otro prefijo (`<prefijo>N`): servidores simulados en pruebas y E2E
    /// (`--pipe-prefix`, que el shell solo acepta para pipes locales).
    pub fn with_prefix(prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
        }
    }

    /// Ruta completa del pipe de un índice.
    pub fn path(&self, index: u8) -> String {
        format!("{}{index}", self.prefix)
    }
}

#[cfg(windows)]
impl Connector for NamedPipeConnector {
    type Stream = tokio::net::windows::named_pipe::NamedPipeClient;

    async fn open(&self, index: u8) -> Result<Self::Stream, OpenError> {
        let path = self.path(index);
        let mut retries = 0;
        loop {
            match tokio::net::windows::named_pipe::ClientOptions::new().open(&path) {
                Ok(client) => return Ok(client),
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(OpenError::NotFound),
                Err(e) if e.raw_os_error() == Some(Self::ERROR_PIPE_BUSY) => {
                    if retries == Self::BUSY_RETRIES {
                        return Err(OpenError::Busy);
                    }
                    retries += 1;
                    tokio::time::sleep(Self::BUSY_WAIT).await;
                }
                Err(e) => return Err(OpenError::Io(e)),
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn paths_use_the_prefix_and_index() {
        assert_eq!(
            NamedPipeConnector::discord().path(0),
            r"\\?\pipe\discord-ipc-0"
        );
        assert_eq!(
            NamedPipeConnector::with_prefix(r"\\.\pipe\prueba-").path(9),
            r"\\.\pipe\prueba-9"
        );
        assert_eq!(NamedPipeConnector::discord().indices(), 0..=9);
    }

    #[tokio::test]
    async fn missing_pipe_is_not_found() {
        let connector = NamedPipeConnector::with_prefix(format!(
            r"\\.\pipe\presenceforge-unit-{}-inexistente-",
            std::process::id()
        ));
        assert!(matches!(connector.open(0).await, Err(OpenError::NotFound)));
    }
}
