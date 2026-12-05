//! Comandos que la UI puede invocar (`docs/ARCHITECTURE.md` §8).
//!
//! Cada comando está declarado en `build.rs` y concedido en `capabilities/main.json`.
//! Los argumentos se validan en Rust (el motor sanea y valida todo); los errores vuelven
//! como `{ message }` y nunca provocan un pánico.

// Tauri inyecta los argumentos de los comandos por valor; no pueden ser referencias.
#![allow(clippy::needless_pass_by_value)]

use std::path::PathBuf;

use presenceforge_core::config::{Config, Mode};
use presenceforge_core::discord::validate::is_safe_https_url;
use presenceforge_core::engine::EngineError;
use presenceforge_core::engine::view::{AppInfo, AutostartView, PreviewView, Snapshot, ToastLevel};
use presenceforge_core::preset::{ActivityTemplate, Preset, PresetId};
use presenceforge_core::store::{self, pfpreset};
use presenceforge_core::template::Lang;
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};

use crate::app::{self, AppState};
use crate::{events, platform, shortcuts, window};

/// Error serializable hacia la UI.
#[derive(Debug, serde::Serialize)]
pub(crate) struct CommandError {
    message: String,
}

impl CommandError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl From<tauri::Error> for CommandError {
    fn from(error: tauri::Error) -> Self {
        Self::new(error.to_string())
    }
}

impl From<EngineError> for CommandError {
    fn from(error: EngineError) -> Self {
        Self::new(error.message)
    }
}

impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        Self::new(format!("error de disco: {error}"))
    }
}

type CommandResult<T = ()> = Result<T, CommandError>;

// ── Estado ────────────────────────────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    state.engine.snapshot()
}

fn autostart_view() -> AutostartView {
    let current = platform::autostart_read();
    let expected = std::env::current_exe()
        .ok()
        .map(|exe| platform::autostart_command(&exe));
    AutostartView {
        enabled: current.is_some(),
        disabled_by_user: current.is_some() && platform::autostart_disabled_by_user(),
        path_matches: current.is_some() && current == expected,
    }
}

#[tauri::command]
pub(crate) fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        mica: state.mica,
        system_lang: match state.lang {
            Lang::Es => "es".into(),
            Lang::En => "en".into(),
        },
        autostart: autostart_view(),
    }
}

// ── Biblioteca ────────────────────────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn preset_create(state: State<'_, AppState>, preset: Preset) -> CommandResult<PresetId> {
    Ok(state.engine.preset_create(preset)?)
}

#[tauri::command]
pub(crate) fn preset_update(
    state: State<'_, AppState>,
    preset: Preset,
    edit_key: Option<String>,
) -> CommandResult {
    Ok(state.engine.preset_update(preset, edit_key.as_deref())?)
}

#[tauri::command]
pub(crate) fn preset_delete(state: State<'_, AppState>, id: PresetId) -> CommandResult {
    Ok(state.engine.preset_delete(&id)?)
}

#[tauri::command]
pub(crate) fn preset_duplicate(
    state: State<'_, AppState>,
    id: PresetId,
    suffix: String,
) -> CommandResult<PresetId> {
    let suffix: String = suffix.chars().take(16).collect();
    Ok(state.engine.preset_duplicate(&id, &suffix)?)
}

#[tauri::command]
pub(crate) fn preset_reorder(state: State<'_, AppState>, order: Vec<PresetId>) -> CommandResult {
    Ok(state.engine.preset_reorder(&order)?)
}

#[tauri::command]
pub(crate) fn preset_set_favorite(
    state: State<'_, AppState>,
    id: PresetId,
    favorite: bool,
) -> CommandResult {
    Ok(state.engine.preset_set_favorite(&id, favorite)?)
}

#[tauri::command]
pub(crate) fn preset_reset(state: State<'_, AppState>, id: PresetId) -> CommandResult {
    Ok(state.engine.preset_reset(&id)?)
}

#[tauri::command]
pub(crate) fn presets_reset_builtin(state: State<'_, AppState>) -> CommandResult<usize> {
    Ok(state.engine.presets_reset_builtin()?)
}

#[tauri::command]
pub(crate) fn history_undo(state: State<'_, AppState>) -> CommandResult<bool> {
    Ok(state.engine.undo()?)
}

#[tauri::command]
pub(crate) fn history_redo(state: State<'_, AppState>) -> CommandResult<bool> {
    Ok(state.engine.redo()?)
}

/// Importa archivos ya elegidos (diálogo o arrastrar y soltar) y avisa del resultado.
pub(crate) fn import_paths<R: Runtime>(app: &AppHandle<R>, paths: &[PathBuf]) -> Vec<PresetId> {
    let Some(state) = app.try_state::<AppState>() else {
        return Vec::new();
    };
    let mut imported = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let is_preset = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(pfpreset::EXTENSION));
        let result = if is_preset {
            read_limited(path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| state.engine.import(&bytes).map_err(|e| e.message))
        } else {
            Err("solo se pueden importar archivos .pfpreset".to_owned())
        };
        match result {
            Ok(ids) => {
                state.engine.notify(
                    ToastLevel::Success,
                    &format!("{} preset(s) importados de {name}", ids.len()),
                    Some("importDone"),
                );
                imported.extend(ids);
            }
            Err(error) => state.engine.notify(
                ToastLevel::Error,
                &format!("No se pudo importar {name}: {error}"),
                Some("importFailed"),
            ),
        }
    }
    imported
}

fn read_limited(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let size = std::fs::metadata(path)?.len();
    if size > u64::try_from(pfpreset::MAX_BYTES).unwrap_or(u64::MAX) {
        return Err(std::io::Error::other("el archivo pesa más de 1 MiB"));
    }
    std::fs::read(path)
}

#[tauri::command]
pub(crate) async fn presets_import<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
) -> CommandResult<Vec<PresetId>> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .add_filter("PresenceForge", &[pfpreset::EXTENSION])
            .set_parent(&window)
            .pick_files()
    })
    .await
    .map_err(|e| CommandError::new(e.to_string()))?;
    Ok(picked.map_or_else(Vec::new, |paths| import_paths(&app, &paths)))
}

#[tauri::command]
pub(crate) async fn presets_export<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    ids: Vec<PresetId>,
    include_app_id: bool,
) -> CommandResult<bool> {
    let state = app.state::<AppState>();
    let text = state.engine.export(&ids, include_app_id)?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .add_filter("PresenceForge", &[pfpreset::EXTENSION])
            .set_file_name(format!("presets.{}", pfpreset::EXTENSION))
            .set_parent(&window)
            .save_file()
    })
    .await
    .map_err(|e| CommandError::new(e.to_string()))?;
    let Some(mut path) = picked else {
        return Ok(false);
    };
    // Siempre `.pfpreset`, aunque se escriba otra extensión: así se puede volver a importar.
    let ext_ok = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(pfpreset::EXTENSION));
    if !ext_ok {
        path = store::atomic::sibling(&path, &format!(".{}", pfpreset::EXTENSION));
    }
    store::atomic::write_replacing(&path, text.as_bytes())?;
    Ok(true)
}

#[tauri::command]
pub(crate) fn render_preview(
    state: State<'_, AppState>,
    id: Option<PresetId>,
    title: String,
    activity: ActivityTemplate,
) -> PreviewView {
    state.engine.preview(id.as_ref(), &title, &activity)
}

// ── Activación ────────────────────────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn activate(state: State<'_, AppState>, id: PresetId) -> CommandResult {
    Ok(state.engine.activate(&id)?)
}

#[tauri::command]
pub(crate) fn deactivate(state: State<'_, AppState>) -> CommandResult {
    Ok(state.engine.deactivate()?)
}

#[tauri::command]
pub(crate) fn pause(state: State<'_, AppState>) -> CommandResult {
    Ok(state.engine.set_paused(true)?)
}

#[tauri::command]
pub(crate) fn resume(state: State<'_, AppState>) -> CommandResult {
    Ok(state.engine.set_paused(false)?)
}

#[tauri::command]
pub(crate) fn next_preset(state: State<'_, AppState>) -> CommandResult {
    Ok(state.engine.next_preset()?)
}

#[tauri::command]
pub(crate) fn set_mode(state: State<'_, AppState>, mode: Mode) -> CommandResult {
    Ok(state.engine.set_mode(mode)?)
}

// ── Ajustes ───────────────────────────────────────────────────────────────────────────

#[tauri::command]
pub(crate) fn config_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    config: Config,
) -> CommandResult<Vec<String>> {
    let before = state.engine.config().shortcuts;
    let notices = state.engine.config_update(config)?;
    let after = state.engine.config().shortcuts;
    if before != after {
        shortcuts::apply(&app, &after);
    }
    Ok(notices)
}

#[tauri::command]
pub(crate) fn shortcut_check(text: String) -> CommandResult {
    shortcuts::parse(&text).map(drop).map_err(CommandError::new)
}

#[tauri::command]
pub(crate) fn autostart_set(enabled: bool) -> CommandResult<AutostartView> {
    let command = if enabled {
        Some(platform::autostart_command(&std::env::current_exe()?))
    } else {
        None
    };
    platform::autostart_write(command.as_deref())?;
    Ok(autostart_view())
}

#[tauri::command]
pub(crate) fn open_external(url: String) -> CommandResult {
    if !is_safe_https_url(&url) {
        return Err(CommandError::new(
            "solo se pueden abrir enlaces https:// válidos",
        ));
    }
    platform::open_url(&url)?;
    Ok(())
}

#[tauri::command]
pub(crate) fn open_data_dir(state: State<'_, AppState>) -> CommandResult {
    // Una carpeta propia, nunca una ruta que venga de la UI.
    let dir = state.data.root.display().to_string();
    platform::open_url(&dir)?;
    Ok(())
}

// ── Ventana ───────────────────────────────────────────────────────────────────────────

/// La UI ya pintó su primer fotograma: se muestra la ventana.
#[tauri::command]
pub(crate) fn ui_ready<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    window::reveal(&window)?;
    if let Some(pending) = window.try_state::<events::PendingToasts>() {
        pending.ready(&window);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn window_minimize<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    window.minimize()?;
    Ok(())
}

#[tauri::command]
pub(crate) fn window_toggle_maximize<R: Runtime>(window: WebviewWindow<R>) -> CommandResult {
    if window.is_maximized()? {
        window.unmaximize()?;
    } else {
        window.maximize()?;
    }
    Ok(())
}

/// Cierra la ventana: a la bandeja (destruyéndola, D-024) o sale, según Ajustes.
#[tauri::command]
pub(crate) fn window_close<R: Runtime>(app: AppHandle<R>) {
    window::close(&app);
}

/// Sale de la aplicación (limpia la presencia antes).
#[tauri::command]
pub(crate) fn quit_app<R: Runtime>(app: AppHandle<R>) {
    app::quit(&app);
}
