//! Ventana principal: creación y presentación.

use std::time::Duration;

use tauri::window::Color;
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// Etiqueta única de la ventana principal.
pub(crate) const MAIN_LABEL: &str = "main";

/// Fondo de la ventana antes de que pinte la UI (coincide con el tema oscuro).
const BACKGROUND: Color = Color(15, 17, 21, 255);

/// Si la UI no avisa en este tiempo, la ventana se muestra igualmente (nunca invisible).
const SHOW_FALLBACK: Duration = Duration::from_secs(3);

/// Crea la ventana principal, oculta hasta `ui_ready`.
pub(crate) fn create_main_window<R: Runtime>(
    app: &AppHandle<R>,
) -> tauri::Result<WebviewWindow<R>> {
    let window = WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
        .title(presenceforge_core::PRODUCT_NAME)
        .inner_size(1120.0, 740.0)
        .min_inner_size(820.0, 560.0)
        .center()
        .decorations(false)
        .shadow(true)
        .visible(false)
        .background_color(BACKGROUND)
        .browser_accelerator_keys(false)
        .build()?;

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_FALLBACK).await;
        if let Some(window) = handle.get_webview_window(MAIN_LABEL)
            && !window.is_visible().unwrap_or(true)
        {
            // Ignorar el error: si la ventana ya no existe, no hay nada que mostrar.
            let _ = reveal(&window);
        }
    });

    Ok(window)
}

/// Muestra y enfoca la ventana.
pub(crate) fn reveal<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    window.show()?;
    window.set_focus()
}
