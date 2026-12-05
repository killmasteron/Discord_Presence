import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import type { Snapshot } from '../bindings/Snapshot';
import type { StatusView } from '../bindings/StatusView';
import type { Toast } from '../bindings/Toast';

/**
 * Comandos que el shell expone a la UI. Debe coincidir con `src-tauri/build.rs`
 * (allowlist) y `generate_handler!` en `src-tauri/src/main.rs` (lo comprueba un test).
 */
export const COMMANDS = [
  'get_snapshot',
  'app_info',
  'preset_create',
  'preset_update',
  'preset_delete',
  'preset_duplicate',
  'preset_reorder',
  'preset_set_favorite',
  'preset_reset',
  'presets_reset_builtin',
  'history_undo',
  'history_redo',
  'presets_import',
  'presets_export',
  'render_preview',
  'activate',
  'deactivate',
  'pause',
  'resume',
  'next_preset',
  'set_mode',
  'config_update',
  'shortcut_check',
  'autostart_set',
  'open_external',
  'open_data_dir',
  'ui_ready',
  'window_minimize',
  'window_toggle_maximize',
  'window_close',
  'quit_app',
] as const;

export type Command = (typeof COMMANDS)[number];

/** Eventos del núcleo hacia la UI. */
export const EVENTS = ['snapshot', 'status', 'toast'] as const;
export type EventName = (typeof EVENTS)[number];

/** Contenido de cada evento. */
export interface EventPayloads {
  snapshot: Snapshot;
  status: StatusView;
  toast: Toast;
}

/** Transporte hacia el núcleo (Tauri real o el simulado de `mock.ts`). */
export interface Backend {
  invoke<T>(command: Command, args?: Record<string, unknown>): Promise<T>;
  listen<E extends EventName>(event: E, handler: (payload: EventPayloads[E]) => void): Promise<() => void>;
}

/** ¿Se ejecuta dentro de Tauri? (falso en el navegador de Vite o en tests). */
export function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export const tauriBackend: Backend = {
  invoke: (command, args) => invoke(command, args),
  listen: (event, handler) =>
    listen<EventPayloads[typeof event]>(event, (e) => {
      handler(e.payload);
    }),
};

/** Invoca un comando sin argumentos; fuera de Tauri no hace nada. */
export async function call(command: Command): Promise<void> {
  if (!isTauri()) return;
  await invoke(command);
}
