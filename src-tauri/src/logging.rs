//! Logs en `data/logs` (rotación diaria, 7 archivos). Nunca se registran datos
//! personales: ni el usuario de Discord, ni textos de presets, ni rutas del usuario más
//! allá de la carpeta de datos.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;

/// Archivos de log que se conservan.
const KEEP: usize = 7;

/// Inicia los logs; devuelve el guardián que vacía el búfer al salir. Si la carpeta no
/// se puede crear, la app sigue sin logs.
pub(crate) fn init(dir: &Path) -> Option<WorkerGuard> {
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("presenceforge")
        .filename_suffix("log")
        .max_log_files(KEEP)
        .build(dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    // Solo nuestros mensajes en `info` (versión, arranque, apagado); las dependencias, a
    // partir de `warn`, para que ningún mensaje ajeno deje rutas u otros datos del equipo.
    let filter = EnvFilter::try_from_env("PRESENCEFORGE_LOG")
        .unwrap_or_else(|_| EnvFilter::new("warn,presenceforge=info,presenceforge_core=info"));
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false)
        .with_env_filter(filter)
        .try_init()
        .ok()?;
    Some(guard)
}
