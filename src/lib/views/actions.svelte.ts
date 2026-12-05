import { api } from '../api';
import { newPreset } from '../presets';
import type { PresetView } from '../bindings/PresetView';
import { t } from '../i18n/index.svelte';
import { toPreset } from '../presets';
import { app, attempt, request } from '../stores/app.svelte';
import { toasts } from '../stores/toasts.svelte';
import { ui } from '../stores/ui.svelte';

/** Contenido de la biblioteca (sin estado de ejecución) para comparar versiones. */
const contents = (presets: readonly PresetView[]): string =>
  JSON.stringify(presets.map((p) => toPreset($state.snapshot(p))));

/**
 * Borra sin preguntar y ofrece deshacer (más rápido que un diálogo). «Deshacer» usa el
 * historial del núcleo solo si la biblioteca sigue tal cual quedó tras borrar; si hubo otro
 * cambio entre medias, recrea el preset desde la copia en lugar de deshacer ese otro cambio.
 */
export async function deletePreset(preset: PresetView): Promise<void> {
  const copy = toPreset($state.snapshot(preset));
  const expected = contents(app.presets.filter((p) => p.id !== preset.id));
  const ok = await attempt(() => api.presetDelete(preset.id));
  if (!ok) return;
  if (ui.selectedId === preset.id) ui.selectedId = null;
  toasts.push('info', t('library.deleted', { title: preset.title }), {
    label: t('actions.undo'),
    run: () => {
      if (contents(app.presets) === expected) void attempt(api.undo);
      else void request(() => api.presetCreate({ ...copy, builtin: null }));
    },
  });
}

export async function createPreset(): Promise<void> {
  const id = await request(() => api.presetCreate(newPreset(t('actions.newPreset'))));
  if (id !== undefined) ui.edit(id);
}

export async function duplicatePreset(id: string): Promise<void> {
  // La copia debe incluir lo que el editor aún no ha guardado.
  await ui.flushEditor?.();
  const copy = await request(() => api.presetDuplicate(id, t('library.copySuffix')));
  if (copy === undefined) return;
  ui.selectedId = copy;
  toasts.push('success', t('library.duplicated'));
}
