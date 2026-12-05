import { invoke } from '@tauri-apps/api/core';

/**
 * Comandos que el shell expone a la UI. Debe coincidir con `src-tauri/build.rs`
 * (allowlist) y `generate_handler!` en `src-tauri/src/main.rs`.
 */
export const COMMANDS = ['ui_ready', 'window_minimize', 'window_toggle_maximize', 'window_close'] as const;

export type Command = (typeof COMMANDS)[number];

/** ¿Se ejecuta dentro de Tauri? (falso en el navegador de Vite o en tests). */
export function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** Invoca un comando sin argumentos; fuera de Tauri no hace nada. */
export async function call(command: Command): Promise<void> {
  if (!isTauri()) return;
  await invoke(command);
}
