//! Atajos globales (activar/pausar y siguiente preset), registrados desde Rust: funcionan
//! sin ventana y la UI no recibe permisos de `global-shortcut` (§7.3).

use std::sync::Mutex;

use presenceforge_core::config::Shortcuts;
use presenceforge_core::engine::view::ToastLevel;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

use crate::app::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    TogglePause,
    Next,
}

/// Atajos registrados ahora mismo.
#[derive(Debug, Default)]
pub(crate) struct Registered(Mutex<Vec<(u32, Action)>>);

/// Comprueba que un atajo se puede interpretar (para validar en Ajustes).
pub(crate) fn parse(text: &str) -> Result<Shortcut, String> {
    text.parse::<Shortcut>().map_err(|e| e.to_string())
}

/// Sustituye los atajos registrados por los de la configuración. Los fallos (ya usado
/// por otra app, texto inválido) se avisan con un toast.
pub(crate) fn apply<R: Runtime>(app: &AppHandle<R>, shortcuts: &Shortcuts) {
    let manager = app.global_shortcut();
    if let Err(error) = manager.unregister_all() {
        tracing::warn!(%error, "no se pudieron quitar los atajos");
    }
    let mut registered = Vec::new();
    let wanted = [
        (shortcuts.toggle.as_deref(), Action::TogglePause),
        (shortcuts.next.as_deref(), Action::Next),
    ];
    for (text, action) in wanted {
        let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
            continue;
        };
        let result = parse(text).and_then(|shortcut| {
            manager
                .register(shortcut)
                .map(|()| shortcut.id())
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(id) => registered.push((id, action)),
            Err(error) => {
                tracing::warn!(shortcut = text, %error, "atajo no registrado");
                if let Some(state) = app.try_state::<AppState>() {
                    state.engine.notify(
                        ToastLevel::Warning,
                        &format!("No se pudo registrar el atajo «{text}»: puede que otra aplicación ya lo use."),
                        Some("shortcutFailed"),
                    );
                }
            }
        }
    }
    if let Some(state) = app.try_state::<Registered>() {
        *state
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = registered;
    }
}

/// Manejador del plugin: solo actúa al pulsar (no al soltar).
pub(crate) fn handle<R: Runtime>(app: &AppHandle<R>, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state() != ShortcutState::Pressed {
        return;
    }
    let action = app.try_state::<Registered>().and_then(|r| {
        r.0.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|(id, _)| *id == shortcut.id())
            .map(|(_, a)| *a)
    });
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let result = match action {
        Some(Action::TogglePause) => state.engine.toggle_pause().map(drop),
        Some(Action::Next) => state.engine.next_preset(),
        None => Ok(()),
    };
    if let Err(error) = result {
        tracing::warn!(%error, "atajo fallido");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_shortcuts() {
        assert!(parse("Ctrl+Alt+P").is_ok());
        assert!(parse("ctrl+shift+F9").is_ok());
        assert!(parse("Ctrl+Nada+").is_err());
    }
}
