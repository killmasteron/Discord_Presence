//! Shell de escritorio de PresenceForge (Tauri 2).
//!
//! Arranque (`docs/ARCHITECTURE.md` §7.1): argumentos → carpeta de datos → logs →
//! runtime de tokio propio → comprobación de WebView2 → plugins (instancia única primero)
//! → `setup` (store, cliente de Discord, motor, bandeja, atajos). La configuración de
//! Tauri no declara ventanas: la ventana se crea desde Rust salvo con `--tray`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod commands;
mod events;
mod logging;
mod platform;
mod shortcuts;
mod tray;
mod window;

use std::process::ExitCode;

use tauri::RunEvent;
use tauri::utils::config::AppDirectoriesOverride;

fn main() -> ExitCode {
    let args = app::Args::parse(std::env::args());
    if let Err(error) = args.validate() {
        return fail(&error);
    }
    let lang = platform::system_lang();
    let data = match app::resolve_data_dir(&args) {
        Ok(data) => data,
        Err(error) => return fail(&format!("no se encontró la carpeta de datos: {error}")),
    };
    let _log_guard = logging::init(&data.logs());
    tracing::info!(version = presenceforge_core::VERSION, "inicio");

    // Runtime pequeño: la app pasa casi todo el tiempo esperando.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => return fail(&format!("no se pudo crear el runtime: {error}")),
    };
    tauri::async_runtime::set(runtime.handle().clone());

    if tauri::webview_version().is_err() {
        tracing::error!("WebView2 no está instalado");
        platform::webview2_missing_dialog(lang);
        return ExitCode::FAILURE;
    }

    let mut context = tauri::generate_context!();
    if data.portable {
        // Tauri y WebView2 escriben dentro de `data/`: borrar la carpeta desinstala.
        context.config_mut().app.app_directories_override =
            Some(AppDirectoriesOverride::Root(data.root.clone()));
    }

    let setup_args = args.clone();
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            window::show_or_create(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(shortcuts::handle)
                .build(),
        )
        .manage(shortcuts::Registered::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::app_info,
            commands::preset_create,
            commands::preset_update,
            commands::preset_delete,
            commands::preset_duplicate,
            commands::preset_reorder,
            commands::preset_set_favorite,
            commands::preset_reset,
            commands::presets_reset_builtin,
            commands::history_undo,
            commands::history_redo,
            commands::presets_import,
            commands::presets_export,
            commands::render_preview,
            commands::activate,
            commands::deactivate,
            commands::pause,
            commands::resume,
            commands::next_preset,
            commands::set_mode,
            commands::config_update,
            commands::shortcut_check,
            commands::autostart_set,
            commands::open_external,
            commands::open_data_dir,
            commands::ui_ready,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
            commands::quit_app,
        ])
        .setup(move |app| app::setup(app, &setup_args, data.clone()))
        .build(context);

    let app = match built {
        Ok(app) => app,
        Err(error) => return fail(&format!("PresenceForge no pudo arrancar: {error}")),
    };
    // `run_return` (y no `run`, que en Windows termina el proceso sin volver) para que
    // al salir se suelten el runtime y el guard del log, que vuelca las últimas líneas.
    let code = app.run_return(|handle, event| match event {
        // La última ventana se destruyó (cerrar a la bandeja): el proceso sigue vivo.
        // `app.exit(n)` llega con `code: Some(n)` y se deja pasar.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => app::on_exit(handle),
        _ => {}
    });
    drop(runtime);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn fail(message: &str) -> ExitCode {
    tracing::error!(message);
    #[allow(clippy::print_stderr)] // Sin ventana: último recurso además del log.
    {
        eprintln!("{message}");
    }
    ExitCode::FAILURE
}
