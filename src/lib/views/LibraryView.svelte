<script lang="ts">
  import LibraryIcon from '@lucide/svelte/icons/library';
  import Plus from '@lucide/svelte/icons/plus';
  import Redo from '@lucide/svelte/icons/redo-2';
  import Search from '@lucide/svelte/icons/search';
  import Undo from '@lucide/svelte/icons/undo-2';
  import Upload from '@lucide/svelte/icons/upload';
  import Download from '@lucide/svelte/icons/download';
  import { tick } from 'svelte';

  import { api } from '../api';
  import type { PresetView } from '../bindings/PresetView';
  import EmptyState from '../components/EmptyState.svelte';
  import PresetCard from '../components/PresetCard.svelte';
  import { t } from '../i18n/index.svelte';
  import { matches } from '../presets';
  import { app, attempt, request } from '../stores/app.svelte';
  import { toasts } from '../stores/toasts.svelte';
  import { ui } from '../stores/ui.svelte';
  import { createPreset, deletePreset, duplicatePreset } from './actions.svelte';

  type Filter = 'all' | 'favorites' | 'builtin' | 'mine';
  const FILTERS: { id: Filter; key: 'filterAll' | 'filterFavorites' | 'filterBuiltin' | 'filterMine' }[] = [
    { id: 'all', key: 'filterAll' },
    { id: 'favorites', key: 'filterFavorites' },
    { id: 'builtin', key: 'filterBuiltin' },
    { id: 'mine', key: 'filterMine' },
  ];

  let query = $state('');
  let filter = $state<Filter>('all');

  const visible = $derived(
    app.presets.filter(
      (p) =>
        matches(p, query) &&
        (filter === 'all' ||
          (filter === 'favorites' && p.favorite) ||
          (filter === 'builtin' && p.builtin !== null) ||
          (filter === 'mine' && p.builtin === null)),
    ),
  );

  const create = createPreset;

  /** Mueve junto al vecino visible (con búsqueda o filtro, los ocultos no cuentan). */
  async function move(preset: PresetView, delta: number): Promise<void> {
    const shown = visible.map((p) => p.id);
    const neighbour = shown[shown.indexOf(preset.id) + delta];
    if (neighbour === undefined || !shown.includes(preset.id)) return;
    const order = app.presets.map((p) => p.id).filter((id) => id !== preset.id);
    const at = order.indexOf(neighbour);
    order.splice(delta > 0 ? at + 1 : at, 0, preset.id);
    await attempt(() => api.presetReorder(order));
    await tick();
    document.querySelector<HTMLElement>(`[data-preset="${preset.id}"]`)?.focus();
  }

  async function reset(preset: PresetView): Promise<void> {
    const ok = await ui.confirm({
      title: t('library.resetConfirmTitle', { title: preset.title }),
      body: t('library.resetConfirmBody'),
      confirmLabel: t('actions.reset'),
      danger: false,
    });
    if (ok) await attempt(() => api.presetReset(preset.id));
  }

  async function exportPresets(ids: string[]): Promise<void> {
    if (await request(() => api.export(ids, false))) toasts.push('success', t('library.exported'));
  }
</script>

<div class="flex h-full flex-col">
  <header class="flex flex-wrap items-end gap-3 px-8 pt-7 pb-4">
    <div class="mr-auto">
      <h1 class="text-2xl font-semibold tracking-tight">{t('library.title')}</h1>
      <p class="text-sm text-ink-muted">{t('library.subtitle', { count: app.presets.length })}</p>
    </div>
    <div class="flex items-center gap-1">
      <button
        type="button"
        class="pf-icon-btn"
        aria-label={t('actions.undo')}
        title="{t('actions.undo')} (Ctrl+Z)"
        disabled={!app.snapshot?.canUndo}
        onclick={() => attempt(api.undo)}><Undo size={16} /></button
      >
      <button
        type="button"
        class="pf-icon-btn"
        aria-label={t('actions.redo')}
        title="{t('actions.redo')} (Ctrl+Y)"
        disabled={!app.snapshot?.canRedo}
        onclick={() => attempt(api.redo)}><Redo size={16} /></button
      >
      <button type="button" class="pf-btn pf-btn-ghost" onclick={() => attempt(api.import)}>
        <Upload size={15} aria-hidden="true" />{t('actions.import')}
      </button>
      <button type="button" class="pf-btn pf-btn-ghost" onclick={() => exportPresets([])}>
        <Download size={15} aria-hidden="true" />{t('actions.exportAll')}
      </button>
      <button
        type="button"
        class="pf-btn pf-btn-primary"
        title="{t('actions.newPreset')} (Ctrl+N)"
        onclick={create}
      >
        <Plus size={15} aria-hidden="true" />{t('actions.newPreset')}
      </button>
    </div>
  </header>

  <div class="flex flex-wrap items-center gap-3 px-8 pb-4">
    <label class="relative min-w-60 flex-1">
      <span class="sr-only">{t('library.search')}</span>
      <Search
        size={15}
        class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-ink-faint"
        aria-hidden="true"
      />
      <input class="pf-input pl-8" type="search" placeholder={t('library.search')} bind:value={query} />
    </label>
    <div
      class="flex rounded-md border border-line bg-surface-1 p-0.5"
      role="group"
      aria-label={t('library.title')}
    >
      {#each FILTERS as f (f.id)}
        <button
          type="button"
          aria-pressed={filter === f.id}
          class="rounded-[5px] px-3 py-1 text-sm transition-colors {filter === f.id
            ? 'bg-surface-3 font-medium text-ink'
            : 'text-ink-muted hover:text-ink'}"
          onclick={() => (filter = f.id)}>{t(`library.${f.key}`)}</button
        >
      {/each}
    </div>
  </div>

  <div class="flex-1 overflow-y-auto px-8 pb-8">
    {#if app.presets.length === 0}
      <EmptyState title={t('library.emptyTitle')} body={t('library.emptyBody')}>
        {#snippet icon()}<LibraryIcon size={22} />{/snippet}
        <button type="button" class="pf-btn pf-btn-primary" onclick={create}>{t('actions.newPreset')}</button>
        <button type="button" class="pf-btn pf-btn-secondary" onclick={() => attempt(api.presetsResetBuiltin)}
          >{t('settings.resetBuiltins')}</button
        >
      </EmptyState>
    {:else if visible.length === 0}
      <EmptyState title={t('library.noResultsTitle')} body={t('library.noResultsBody', { query })} />
    {:else}
      <ul class="grid grid-cols-[repeat(auto-fill,minmax(270px,1fr))] gap-3" aria-label={t('library.title')}>
        {#each visible as preset (preset.id)}
          <PresetCard
            {preset}
            active={app.activeId === preset.id}
            selected={ui.selectedId === preset.id}
            onselect={() => (ui.selectedId = preset.id)}
            onactivate={() => attempt(() => api.activate(preset.id))}
            onedit={() => {
              ui.edit(preset.id);
            }}
            onduplicate={() => duplicatePreset(preset.id)}
            ondelete={() => deletePreset(preset)}
            onfavorite={() => attempt(() => api.presetSetFavorite(preset.id, !preset.favorite))}
            onreset={() => reset(preset)}
            onexport={() => exportPresets([preset.id])}
            onmove={(delta: number) => move(preset, delta)}
          />
        {/each}
      </ul>
      <p class="mt-4 text-center text-xs text-ink-faint">{t('library.reorderHint')}</p>
    {/if}
  </div>
</div>
