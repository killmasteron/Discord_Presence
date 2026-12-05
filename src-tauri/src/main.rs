//! Shell de escritorio de PresenceForge (Tauri 2).
//!
//! La configuración no declara ventanas: la ventana principal se crea desde Rust,
//! invisible hasta que la UI avisa con `ui_ready` (sin destello blanco).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::ui_ready,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_close,
        ])
        .setup(|app| {
            window::create_main_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!());

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            #[allow(clippy::print_stderr)] // Sin ventana ni logs todavía: último recurso.
            {
                eprintln!("PresenceForge no pudo arrancar: {error}");
            }
            ExitCode::FAILURE
        }
    }
}
