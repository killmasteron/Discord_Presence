//! Comandos que la UI puede invocar.
//!
//! Cada comando está declarado en `build.rs` y concedido en `capabilities/main.json`.
//! Los errores se devuelven como texto: la UI los muestra, nunca provocan un pánico.

// Tauri inyecta los argumentos de los comandos por valor; no pueden ser referencias.
#![allow(clippy::needless_pass_by_value)]

use tauri::{Runtime, WebviewWindow};

use crate::window;

/// Error serializable hacia la UI.
#[derive(Debug, serde::Serialize)]
pub(crate) struct CommandError {
    message: String,
}

impl From<tauri::Error> for CommandError {
    fn from(error: tauri::Error) -> Self {
        Self {
            message: error.to_string(),
        }
    }
}

type CommandResult = Result<(), CommandError>;

/// La UI ya pintó su primer fotograma: se muestra la ventana.
#[tauri::command]
pub(crate) fn ui_ready<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    window::reveal(&window)?;
    Ok(())
}

#[tauri::command]
pub(crate) fn window_minimize<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    window.minimize()?;
    Ok(())
}

#[tauri::command]
pub(crate) fn window_toggle_maximize<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    if window.is_maximized()? {
        window.unmaximize()?;
    } else {
        window.maximize()?;
    }
    Ok(())
}

/// Cierra la ventana destruyéndola (libera la WebView; ver D-024). Mientras no exista
/// la bandeja (fase 5), destruir la última ventana termina la aplicación.
#[tauri::command]
pub(crate) fn window_close<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    window.destroy()?;
    Ok(())
}
