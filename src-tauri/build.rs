//! Script de compilación de Tauri.
//!
//! Declara de forma explícita los comandos propios que la UI puede invocar. Con este
//! manifiesto Tauri genera un permiso `allow-<comando>` por cada uno y solo deja pasar
//! los que concede `capabilities/main.json` (sin manifiesto, cualquier comando
//! registrado sería invocable; ver `docs/ARCHITECTURE.md` §10).

/// Comandos expuestos a la UI. Mantener en sincronía con `generate_handler!` en `main.rs`.
const COMMANDS: &[&str] = &[
    "ui_ready",
    "window_minimize",
    "window_toggle_maximize",
    "window_close",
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
