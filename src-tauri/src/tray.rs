//! Icono de la bandeja (`docs/ARCHITECTURE.md` §7.3).
//!
//! Clic izquierdo abre la ventana. Clic derecho reconstruye el menú justo antes de
//! mostrarlo (favoritos, recientes, pausa, siguiente, modo, abrir, salir), así no hace
//! falta mantenerlo sincronizado.

use presenceforge_core::config::Mode;
use presenceforge_core::engine::view::TrayModel;
use presenceforge_core::preset::PresetId;
use presenceforge_core::template::Lang;
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

use crate::app::{self, AppState};
use crate::window;

const TRAY_ID: &str = "main";

struct Texts {
    open: &'static str,
    pause: &'static str,
    resume: &'static str,
    next: &'static str,
    automatic: &'static str,
    quit: &'static str,
    favorites: &'static str,
    recent: &'static str,
    none: &'static str,
    paused: &'static str,
}

const ES: Texts = Texts {
    open: "Abrir PresenceForge",
    pause: "Pausar presencia",
    resume: "Reanudar presencia",
    next: "Siguiente preset",
    automatic: "Modo automático",
    quit: "Salir",
    favorites: "Favoritos",
    recent: "Recientes",
    none: "Sin presencia",
    paused: "En pausa",
};

const EN: Texts = Texts {
    open: "Open PresenceForge",
    pause: "Pause presence",
    resume: "Resume presence",
    next: "Next preset",
    automatic: "Automatic mode",
    quit: "Quit",
    favorites: "Favorites",
    recent: "Recent",
    none: "No presence",
    paused: "Paused",
};

fn texts<R: Runtime>(app: &AppHandle<R>) -> &'static Texts {
    let Some(state) = app.try_state::<AppState>() else {
        return &ES;
    };
    let lang = match state.engine.config().locale {
        presenceforge_core::config::Locale::Es => Lang::Es,
        presenceforge_core::config::Locale::En => Lang::En,
        presenceforge_core::config::Locale::System => state.lang,
    };
    match lang {
        Lang::Es => &ES,
        Lang::En => &EN,
    }
}

/// Crea el icono de la bandeja.
pub(crate) fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(presenceforge_core::PRODUCT_NAME)
        .show_menu_on_left_click(false)
        .show_menu_on_right_click(false)
        .on_menu_event(on_menu)
        .on_tray_icon_event(on_icon);
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    refresh_tooltip(app);
    Ok(())
}

#[allow(clippy::needless_pass_by_value)] // Firma impuesta por Tauri.
fn on_icon<R: Runtime>(tray: &TrayIcon<R>, event: TrayIconEvent) {
    let TrayIconEvent::Click {
        button,
        button_state: MouseButtonState::Up,
        ..
    } = event
    else {
        return;
    };
    let app = tray.app_handle();
    match button {
        MouseButton::Left => window::show_or_create(app),
        MouseButton::Right => match build_menu(app) {
            Ok(menu) => {
                let _ = tray.set_menu(Some(menu));
                let _ = tray.show_menu();
            }
            Err(error) => tracing::warn!(%error, "no se pudo construir el menú"),
        },
        MouseButton::Middle => {}
    }
}

fn model<R: Runtime>(app: &AppHandle<R>) -> TrayModel {
    app.try_state::<AppState>()
        .map(|s| s.engine.tray_model())
        .unwrap_or_default()
}

fn short(title: &str) -> String {
    let mut t: String = title.chars().take(40).collect();
    if title.chars().count() > 40 {
        t.push('…');
    }
    t
}

fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let t = texts(app);
    let m = model(app);
    let menu = Menu::new(app)?;
    let header = match (&m.effective_title, m.paused) {
        (_, true) => t.paused.to_owned(),
        (Some(title), false) => format!("▶ {}", short(title)),
        (None, false) => t.none.to_owned(),
    };
    menu.append(&MenuItem::with_id(
        app,
        "header",
        header,
        false,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let add_presets = |label: &str, list: &[(PresetId, String)]| -> tauri::Result<()> {
        if list.is_empty() {
            return Ok(());
        }
        menu.append(&MenuItem::with_id(
            app,
            format!("label:{label}"),
            label,
            false,
            None::<&str>,
        )?)?;
        for (id, title) in list {
            let checked = m.effective.as_ref() == Some(id) && !m.paused;
            menu.append(&CheckMenuItem::with_id(
                app,
                format!("preset:{id}"),
                short(title),
                true,
                checked,
                None::<&str>,
            )?)?;
        }
        menu.append(&PredefinedMenuItem::separator(app)?)
    };
    add_presets(t.favorites, &m.favorites)?;
    add_presets(t.recent, &m.recent)?;
    let pause = if m.paused { t.resume } else { t.pause };
    menu.append(&MenuItem::with_id(app, "pause", pause, true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "next", t.next, true, None::<&str>)?)?;
    menu.append(&CheckMenuItem::with_id(
        app,
        "mode",
        t.automatic,
        true,
        m.automatic,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "open", t.open, true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "quit", t.quit, true, None::<&str>)?)?;
    Ok(menu)
}

#[allow(clippy::needless_pass_by_value)] // Firma impuesta por Tauri.
fn on_menu<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let engine = &state.engine;
    let result = match id {
        "open" => {
            window::show_or_create(app);
            Ok(())
        }
        "quit" => {
            app::quit(app);
            Ok(())
        }
        "pause" => engine.toggle_pause().map(drop),
        "next" => engine.next_preset(),
        "mode" => {
            let mode = if engine.tray_model().automatic {
                Mode::Manual
            } else {
                Mode::Automatic
            };
            engine.set_mode(mode)
        }
        other => match other
            .strip_prefix("preset:")
            .and_then(|raw| PresetId::try_from(raw.to_owned()).ok())
        {
            Some(preset) => engine.activate(&preset),
            None => Ok(()),
        },
    };
    if let Err(error) = result {
        tracing::warn!(%error, "acción de la bandeja fallida");
    }
}

/// Actualiza el texto emergente con el estado actual.
pub(crate) fn refresh_tooltip<R: Runtime>(app: &AppHandle<R>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let t = texts(app);
    let m = model(app);
    let detail = match (&m.effective_title, m.paused) {
        (_, true) => t.paused.to_owned(),
        (Some(title), false) => short(title),
        (None, false) => t.none.to_owned(),
    };
    let _ = tray.set_tooltip(Some(format!(
        "{} — {detail}",
        presenceforge_core::PRODUCT_NAME
    )));
}
