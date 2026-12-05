//! Arranque y ciclo de vida (`docs/ARCHITECTURE.md` §7.1–7.2): carpeta de datos, logs,
//! cliente de Discord, motor, bandeja, atajos y apagado ordenado.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use presenceforge_core::discord::{ClientConfig, DiscordClient, NamedPipeConnector};
use presenceforge_core::engine::view::ToastLevel;
use presenceforge_core::engine::{Engine, EngineDeps, EngineHandle, SystemClock};
use presenceforge_core::store::{DataDir, Store};
use presenceforge_core::template::Lang;
use tauri::{AppHandle, Manager, Runtime};

use crate::{events, platform, shortcuts, tray, window};

/// Tiempo máximo para limpiar la presencia al salir.
pub(crate) const SHUTDOWN_LIMIT: Duration = Duration::from_secs(3);

/// Argumentos de la línea de órdenes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Args {
    /// Arrancar solo en la bandeja (inicio con Windows).
    pub(crate) tray: bool,
    /// Carpeta de datos explícita (pruebas E2E y benchmarks).
    pub(crate) data_dir: Option<PathBuf>,
    /// Prefijo de pipe alternativo (pruebas con un Discord simulado; nunca el real).
    pub(crate) pipe_prefix: Option<String>,
}

impl Args {
    pub(crate) fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut out = Self::default();
        let mut it = args.into_iter().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--tray" => out.tray = true,
                "--data-dir" => out.data_dir = it.next().map(PathBuf::from),
                "--pipe-prefix" => out.pipe_prefix = it.next(),
                _ => {}
            }
        }
        out
    }

    /// Los argumentos de pruebas solo admiten destinos **locales**: un acceso directo
    /// manipulado no puede apuntar a un pipe o a una carpeta de otro equipo (SMB).
    pub(crate) fn validate(&self) -> Result<(), String> {
        if let Some(prefix) = &self.pipe_prefix {
            let lower = prefix.to_ascii_lowercase();
            let name = lower
                .strip_prefix(r"\\.\pipe\")
                .or_else(|| lower.strip_prefix(r"\\?\pipe\"));
            if !name.is_some_and(|n| !n.is_empty() && !n.contains(['\\', '/'])) {
                return Err(format!(
                    r"--pipe-prefix debe ser un pipe local (\\.\pipe\nombre-): {prefix}"
                ));
            }
        }
        if let Some(dir) = &self.data_dir {
            let text = dir.to_string_lossy();
            let remote = (text.starts_with(r"\\") && !text.starts_with(r"\\?\"))
                || text.to_ascii_lowercase().starts_with(r"\\?\unc\")
                || text.starts_with("//");
            if remote || !dir.is_absolute() {
                return Err(format!(
                    "--data-dir debe ser una carpeta local con ruta absoluta: {text}"
                ));
            }
        }
        Ok(())
    }
}

/// Carpeta de datos según los argumentos y el modo portable.
pub(crate) fn resolve_data_dir(args: &Args) -> Result<DataDir, String> {
    if let Some(dir) = &args.data_dir {
        return Ok(DataDir {
            root: dir.clone(),
            portable: true,
        });
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_dir = exe.parent().ok_or("ruta del ejecutable sin carpeta")?;
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    DataDir::resolve(exe_dir, appdata.as_deref()).map_err(|e| e.to_string())
}

struct Owners {
    engine: Engine,
    client: DiscordClient,
}

/// Estado compartido del shell.
pub(crate) struct AppState {
    pub(crate) engine: EngineHandle,
    pub(crate) data: DataDir,
    pub(crate) mica: bool,
    pub(crate) lang: Lang,
    owners: Mutex<Option<Owners>>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("data", &self.data)
            .field("mica", &self.mica)
            .finish_non_exhaustive()
    }
}

impl AppState {
    fn owners(&self) -> MutexGuard<'_, Option<Owners>> {
        self.owners.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `setup` de Tauri: arranca todo dentro del runtime de la app.
pub(crate) fn setup<R: Runtime>(
    app: &tauri::App<R>,
    args: &Args,
    data: DataDir,
) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    // Antes que el motor: sus avisos de arranque esperan aquí a la UI.
    app.manage(events::PendingToasts::default());
    let store = Store::open(data.clone())?;
    let connector = match &args.pipe_prefix {
        Some(prefix) => NamedPipeConnector::with_prefix(prefix.clone()),
        None => NamedPipeConnector::discord(),
    };
    let lang = platform::system_lang();
    let (client, engine) = tauri::async_runtime::block_on(async {
        let client = DiscordClient::spawn(connector, ClientConfig::default())?;
        let deps = EngineDeps {
            store,
            clock: Arc::new(SystemClock),
            offset: Arc::new(platform::WindowsOffset),
            presence: Arc::new(client.handle()),
            status: client.status(),
            events: Arc::new(events::UiEvents::new(handle.clone())),
            processes: Arc::new(platform::Toolhelp),
            seed: seed(),
            system_lang: lang,
        };
        let engine = Engine::start(deps)?;
        Ok::<_, presenceforge_core::discord::NoRuntime>((client, engine))
    })?;
    let engine_handle = engine.handle();
    app.manage(AppState {
        engine: engine_handle.clone(),
        data,
        mica: platform::windows_build() >= 22_000,
        lang,
        owners: Mutex::new(Some(Owners { engine, client })),
    });

    tray::create(&handle)?;
    shortcuts::apply(&handle, &engine_handle.snapshot().config.shortcuts);
    check_autostart_path(&engine_handle);
    tracing::info!(
        portable = engine_handle.snapshot().portable,
        "arranque completo"
    );

    if !args.tray {
        window::show_or_create(&handle);
    }
    Ok(())
}

fn seed() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| {
            d.as_secs().rotate_left(30) ^ u64::from(d.subsec_nanos())
        });
    now ^ u64::from(std::process::id()).rotate_left(32)
}

/// Si el exe se movió desde que se activó el inicio con Windows, avisa (la UI ofrece
/// actualizar la ruta en Ajustes).
fn check_autostart_path(engine: &EngineHandle) {
    let (Some(current), Ok(exe)) = (platform::autostart_read(), std::env::current_exe()) else {
        return;
    };
    if current != platform::autostart_command(&exe) {
        engine.notify(
            ToastLevel::Warning,
            "El inicio con Windows apunta a otra ubicación del programa. Actualízalo en Ajustes.",
            Some("autostartMoved"),
        );
    }
}

/// Salida ordenada: guarda, limpia la presencia (con acuse, como mucho 3 s) y cierra.
pub(crate) fn quit<R: Runtime>(app: &AppHandle<R>) {
    let owners = app
        .try_state::<AppState>()
        .and_then(|state| state.owners().take());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(owners) = owners {
            tracing::info!("apagado ordenado");
            owners.engine.shutdown().await;
            owners.client.shutdown(SHUTDOWN_LIMIT).await;
        }
        app.exit(0);
    });
}

/// Último recurso si el sistema cierra la app sin pasar por `quit` (cierre de sesión):
/// guarda lo pendiente. Discord retira la presencia al cerrarse el pipe.
pub(crate) fn on_exit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<AppState>() {
        state.engine.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Args {
        Args::parse(
            std::iter::once("presenceforge.exe")
                .chain(list.iter().copied())
                .map(str::to_owned),
        )
    }

    #[test]
    fn parses_known_arguments_and_ignores_the_rest() {
        assert_eq!(args(&[]), Args::default());
        let a = args(&[
            "--tray",
            "--data-dir",
            "C:\\x",
            "--otra",
            "--pipe-prefix",
            r"\\.\pipe\pf-test-",
        ]);
        assert!(a.tray);
        assert_eq!(a.data_dir, Some(PathBuf::from("C:\\x")));
        assert_eq!(a.pipe_prefix.as_deref(), Some(r"\\.\pipe\pf-test-"));
        assert_eq!(a.validate(), Ok(()));
        assert_eq!(args(&["--data-dir"]).data_dir, None);
        let dir = resolve_data_dir(&a).unwrap();
        assert!(dir.portable && dir.root.as_os_str() == "C:\\x");
    }

    #[test]
    fn test_arguments_only_accept_local_destinations() {
        for prefix in [r"\\?\pipe\pf-e2e-1-", r"\\.\PIPE\x-"] {
            assert_eq!(
                args(&["--pipe-prefix", prefix]).validate(),
                Ok(()),
                "{prefix}"
            );
        }
        for prefix in [
            "pf-test",
            r"\\host\pipe\x-",
            r"\\.\pipe\",
            r"\\.\pipe\a\b-",
            r"\\.\pipe\a/b-",
            r"\\?\UNC\host\pipe\x-",
        ] {
            assert!(
                args(&["--pipe-prefix", prefix]).validate().is_err(),
                "{prefix}"
            );
        }
        for dir in [
            r"\\host\share",
            r"\\?\UNC\host\share",
            "relativa",
            "//host/share",
        ] {
            assert!(args(&["--data-dir", dir]).validate().is_err(), "{dir}");
        }
        assert_eq!(args(&["--data-dir", r"C:\Temp\pf"]).validate(), Ok(()));
    }
}
