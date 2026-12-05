import type { ActivityTemplate } from '../bindings/ActivityTemplate';
import type { AppInfo } from '../bindings/AppInfo';
import type { AutostartView } from '../bindings/AutostartView';
import type { Config } from '../bindings/Config';
import type { Mode } from '../bindings/Mode';
import type { Preset } from '../bindings/Preset';
import type { PresetId } from '../bindings/PresetId';
import type { PreviewView } from '../bindings/PreviewView';
import type { Snapshot } from '../bindings/Snapshot';
import type { StatusView } from '../bindings/StatusView';
import type { Toast } from '../bindings/Toast';
import { createMockBackend } from './mock';
import { type Backend, isTauri, tauriBackend } from './tauri';

/**
 * Fuera de Tauri solo hay núcleo simulado en desarrollo y pruebas; en la build de
 * producción esa rama desaparece y la app falla de forma visible en vez de mostrar datos
 * falsos.
 */
const unavailable: Backend = {
  invoke: () => Promise.reject(new Error('PresenceForge debe abrirse desde su ejecutable')),
  listen: () => Promise.resolve(() => undefined),
};

let backend: Backend = isTauri() ? tauriBackend : import.meta.env.DEV ? createMockBackend() : unavailable;

/** Sustituye el transporte (tests). */
export function setBackend(next: Backend): void {
  backend = next;
}

/** Error de un comando: `{ message }` desde Rust o cualquier otro fallo. */
export function errorMessage(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error && typeof error === 'object' && 'message' in error) {
    return String(error.message);
  }
  return String(error);
}

const run = <T>(command: Parameters<Backend['invoke']>[0], args?: Record<string, unknown>): Promise<T> =>
  backend.invoke<T>(command, args);

/** API tipada del núcleo (`docs/ARCHITECTURE.md` §8). */
export const api = {
  snapshot: () => run<Snapshot>('get_snapshot'),
  appInfo: () => run<AppInfo>('app_info'),

  presetCreate: (preset: Preset) => run<PresetId>('preset_create', { preset }),
  presetUpdate: (preset: Preset, editKey?: string) =>
    run<null>('preset_update', { preset, editKey: editKey ?? null }),
  presetDelete: (id: PresetId) => run<null>('preset_delete', { id }),
  presetDuplicate: (id: PresetId, suffix: string) => run<PresetId>('preset_duplicate', { id, suffix }),
  presetReorder: (order: PresetId[]) => run<null>('preset_reorder', { order }),
  presetSetFavorite: (id: PresetId, favorite: boolean) => run<null>('preset_set_favorite', { id, favorite }),
  presetReset: (id: PresetId) => run<null>('preset_reset', { id }),
  presetsResetBuiltin: () => run<number>('presets_reset_builtin'),
  undo: () => run<boolean>('history_undo'),
  redo: () => run<boolean>('history_redo'),
  import: () => run<PresetId[]>('presets_import'),
  export: (ids: PresetId[], includeAppId: boolean) => run<boolean>('presets_export', { ids, includeAppId }),
  preview: (id: PresetId | null, title: string, activity: ActivityTemplate) =>
    run<PreviewView>('render_preview', { id, title, activity }),

  activate: (id: PresetId) => run<null>('activate', { id }),
  deactivate: () => run<null>('deactivate'),
  pause: () => run<null>('pause'),
  resume: () => run<null>('resume'),
  next: () => run<null>('next_preset'),
  setMode: (mode: Mode) => run<null>('set_mode', { mode }),

  configUpdate: (config: Config) => run<string[]>('config_update', { config }),
  shortcutCheck: (text: string) => run<null>('shortcut_check', { text }),
  autostartSet: (enabled: boolean) => run<AutostartView>('autostart_set', { enabled }),
  openExternal: (url: string) => run<null>('open_external', { url }),
  openDataDir: () => run<null>('open_data_dir'),

  uiReady: () => run<null>('ui_ready'),
  minimize: () => run<null>('window_minimize'),
  toggleMaximize: () => run<null>('window_toggle_maximize'),
  close: () => run<null>('window_close'),
  quit: () => run<null>('quit_app'),

  onSnapshot: (handler: (snapshot: Snapshot) => void) => backend.listen('snapshot', handler),
  onStatus: (handler: (status: StatusView) => void) => backend.listen('status', handler),
  onToast: (handler: (toast: Toast) => void) => backend.listen('toast', handler),
};

export type Api = typeof api;
