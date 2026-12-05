//! Núcleo de PresenceForge.
//!
//! Contiene toda la lógica que no depende de la interfaz: el cliente IPC de Discord
//! (solo `SET_ACTIVITY` por el pipe local oficial), el limitador, la validación de
//! actividades, el motor de automatización, las plantillas y el store. Se compila y
//! se prueba sin Tauri (ver `docs/ARCHITECTURE.md` §3 y `docs/DECISIONS.md` D-002).

pub mod builtin;
pub mod config;
pub mod discord;
pub mod engine;
pub mod library;
pub mod preset;
pub mod store;
pub mod template;
pub mod time;

/// Versión del núcleo (la misma que la del workspace).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Nombre visible del producto.
pub const PRODUCT_NAME: &str = "PresenceForge";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_semver_like() {
        let parts: Vec<&str> = VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "versión inesperada: {VERSION}");
        assert!(parts.iter().all(|p| p.parse::<u32>().is_ok()));
    }

    #[test]
    fn product_name_is_stable() {
        assert_eq!(PRODUCT_NAME, "PresenceForge");
    }
}
