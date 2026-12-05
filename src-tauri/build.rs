//! Script de compilación de Tauri.
//!
//! Declara de forma explícita los comandos propios que la UI puede invocar. Con este
//! manifiesto Tauri genera un permiso `allow-<comando>` por cada uno y solo deja pasar
//! los que concede `capabilities/main.json` (sin manifiesto, cualquier comando
//! registrado sería invocable; ver `docs/ARCHITECTURE.md` §10).

/// Comandos expuestos a la UI. Mantener en sincronía con `generate_handler!` en `main.rs`.
const COMMANDS: &[&str] = &[
    "get_snapshot",
    "app_info",
    "preset_create",
    "preset_update",
    "preset_delete",
    "preset_duplicate",
    "preset_reorder",
    "preset_set_favorite",
    "preset_reset",
    "presets_reset_builtin",
    "history_undo",
    "history_redo",
    "presets_import",
    "presets_export",
    "render_preview",
    "activate",
    "deactivate",
    "pause",
    "resume",
    "next_preset",
    "set_mode",
    "config_update",
    "shortcut_check",
    "autostart_set",
    "open_external",
    "open_data_dir",
    "ui_ready",
    "window_minimize",
    "window_toggle_maximize",
    "window_close",
    "quit_app",
];

fn main() {
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        #[allow(clippy::print_stderr)] // Único canal de error de un build script.
        {
            eprintln!("tauri-build falló: {error:#}");
        }
        std::process::exit(1);
    }
}
