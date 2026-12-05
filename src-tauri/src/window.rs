//! Ventana principal desechable (`docs/ARCHITECTURE.md` §7.2).
//!
//! Cerrar a la bandeja **destruye** la ventana y su WebView (ocultarla no libera memoria);
//! abrirla de nuevo la recrea, invisible hasta que la UI avisa con `ui_ready`.

use std::time::Duration;

use presenceforge_core::config::WindowGeometry;
use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Color, Effect};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use crate::app::{self, AppState};
use crate::events;

/// Etiqueta única de la ventana principal.
pub(crate) const MAIN_LABEL: &str = "main";

/// Fondo antes de que pinte la UI (tema oscuro).
const BACKGROUND: Color = Color(15, 17, 21, 255);

/// Si la UI no avisa en este tiempo, la ventana se muestra igualmente.
const SHOW_FALLBACK: Duration = Duration::from_secs(3);

/// Tamaño mínimo.
const MIN_SIZE: (f64, f64) = (820.0, 560.0);

/// Muestra la ventana o la crea si no existe. Nunca bloquea: la creación se hace en una
/// tarea (en Windows `build()` se bloquea dentro de manejadores síncronos).
pub(crate) fn show_or_create<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.unminimize();
        let _ = reveal(&window);
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for attempt in 0..10 {
            match build(&app) {
                Ok(_) => return,
                // La etiqueta aún no se liberó tras destruir la anterior.
                Err(
                    tauri::Error::WebviewLabelAlreadyExists(_)
                    | tauri::Error::WindowLabelAlreadyExists(_),
                ) => {
                    tokio::time::sleep(Duration::from_millis(50 * (attempt + 1))).await;
                }
                Err(error) => {
                    tracing::error!(%error, "no se pudo crear la ventana");
                    return;
                }
            }
        }
    });
}

fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    // Hasta que la nueva UI avise, los avisos esperan (`events::PendingToasts`).
    if let Some(pending) = app.try_state::<events::PendingToasts>() {
        pending.not_ready();
    }
    let state = app.try_state::<AppState>();
    let mica = state.as_ref().is_some_and(|s| s.mica);
    let geometry = state.as_ref().and_then(|s| s.engine.state().window);

    let mut builder =
        WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
            .title(presenceforge_core::PRODUCT_NAME)
            .inner_size(1120.0, 740.0)
            .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
            .center()
            .decorations(false)
            .shadow(true)
            .visible(false)
            .browser_accelerator_keys(false);
    if let Some(state) = &state
        && state.data.portable
    {
        builder = builder.data_directory(state.data.root.join("webview"));
    }
    builder = if mica {
        builder.transparent(true).effects(WindowEffectsConfig {
            effects: vec![Effect::Mica],
            ..WindowEffectsConfig::default()
        })
    } else {
        builder.background_color(BACKGROUND)
    };
    let window = builder.build()?;

    if let Some(g) = geometry.filter(|g| on_screen(&window, g)) {
        let _ = window.set_size(PhysicalSize::new(g.width, g.height));
        let _ = window.set_position(PhysicalPosition::new(g.x, g.y));
        if g.maximized {
            let _ = window.maximize();
        }
    }

    let app_for_events = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            // Alt+F4 o el sistema: el mismo camino que el botón de cerrar.
            api.prevent_close();
            close(&app_for_events);
        }
        WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
            crate::commands::import_paths(&app_for_events, paths);
        }
        _ => {}
    });

    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_FALLBACK).await;
        if let Some(window) = handle.get_webview_window(MAIN_LABEL)
            && !window.is_visible().unwrap_or(true)
        {
            let _ = reveal(&window);
        }
    });
    Ok(window)
}

/// ¿Cae la esquina superior izquierda (con margen) en algún monitor?
fn on_screen<R: Runtime>(window: &WebviewWindow<R>, g: &WindowGeometry) -> bool {
    if g.width < 200 || g.height < 200 {
        return false;
    }
    window.available_monitors().is_ok_and(|monitors| {
        monitors.iter().any(|m| {
            let (pos, size) = (m.position(), m.size());
            let right = pos.x + i32::try_from(size.width).unwrap_or(0);
            let bottom = pos.y + i32::try_from(size.height).unwrap_or(0);
            (pos.x..right - 100).contains(&(g.x + 50)) && (pos.y..bottom - 50).contains(&(g.y + 10))
        })
    })
}

/// Muestra y enfoca la ventana.
pub(crate) fn reveal<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    window.show()?;
    window.set_focus()
}

fn save_geometry<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let maximized = window.is_maximized().unwrap_or(false);
    if !maximized && let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) {
        state.engine.set_window_geometry(WindowGeometry {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: false,
        });
    } else if let Some(mut g) = state.engine.state().window {
        g.maximized = maximized;
        state.engine.set_window_geometry(g);
    }
}

/// Cerrar: a la bandeja (destruir) o salir, según Ajustes.
pub(crate) fn close<R: Runtime>(app: &AppHandle<R>) {
    let to_tray = app
        .try_state::<AppState>()
        .is_none_or(|s| s.engine.config().close_to_tray);
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        save_geometry(app, &window);
        if to_tray {
            if let Err(error) = window.destroy() {
                tracing::warn!(%error, "no se pudo destruir la ventana");
            }
            return;
        }
    }
    app::quit(app);
}
