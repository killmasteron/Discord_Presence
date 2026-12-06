<script lang="ts">
  import Copy from '@lucide/svelte/icons/copy';
  import Download from '@lucide/svelte/icons/download';
  import Gamepad from '@lucide/svelte/icons/gamepad-2';
  import Headphones from '@lucide/svelte/icons/headphones';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Play from '@lucide/svelte/icons/play';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Star from '@lucide/svelte/icons/star';
  import Trash from '@lucide/svelte/icons/trash-2';
  import Trophy from '@lucide/svelte/icons/trophy';
  import Tv from '@lucide/svelte/icons/tv';

  import type { PresetView } from '../bindings/PresetView';
  import { t } from '../i18n/index.svelte';
  import { imageSource, summary } from '../presets';
  import { app } from '../stores/app.svelte';

  interface Props {
    preset: PresetView;
    active: boolean;
    selected: boolean;
    onactivate: () => void;
    onedit: () => void;
    onduplicate: () => void;
    ondelete: () => void;
    onfavorite: () => void;
    onreset: () => void;
    onexport: () => void;
    onmove: (delta: number) => void;
    onselect: () => void;
  }

  let p: Props = $props();
  const line = $derived(summary(p.preset));
  const KIND_ICON = { playing: Gamepad, listening: Headphones, watching: Tv, competing: Trophy };
  const KindIcon = $derived(KIND_ICON[p.preset.activity.kind]);
  /** URL que no se pudo cargar: se vuelve al icono del tipo. */
  let failed = $state<string | null>(null);
  const thumbnail = $derived.by(() => {
    const image = p.preset.activity.largeImage;
    if (!image.enabled || image.value.image === failed) return null;
    return imageSource(image.value.image, app.config?.showImages ?? true);
  });

  function keydown(event: KeyboardEvent): void {
    if (event.target !== event.currentTarget) return;
    if (event.altKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      p.onmove(event.key === 'ArrowUp' ? -1 : 1);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      p.onedit();
    } else if (event.key === 'Delete') {
      event.preventDefault();
      p.ondelete();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<li
  data-preset={p.preset.id}
  tabindex="0"
  aria-label={p.preset.title}
  aria-current={p.selected ? 'true' : undefined}
  class="pf-card group relative flex flex-col gap-3 p-4 outline-offset-2 transition-[border-color,box-shadow]
    hover:border-line-strong {p.active ? 'border-accent ring-1 ring-accent' : ''}"
  onkeydown={keydown}
  onfocus={p.onselect}
>
  <div class="flex items-start gap-3">
    <span
      class="grid size-10 shrink-0 place-items-center overflow-hidden rounded-[10px] bg-surface-2 text-ink-muted"
      aria-hidden="true"
    >
      {#if thumbnail}<img
          src={thumbnail}
          alt=""
          class="size-full object-cover"
          referrerpolicy="no-referrer"
          onerror={() => {
            failed = p.preset.activity.largeImage.value.image;
          }}
        />{:else}<KindIcon size={18} />{/if}
    </span>
    <div class="min-w-0 flex-1">
      <h3 class="truncate text-[15px] font-semibold">{p.preset.title}</h3>
      <p class="truncate text-sm text-ink-muted">{line || '—'}</p>
    </div>
    <button
      type="button"
      class="pf-icon-btn -mt-1 -mr-1 {p.preset.favorite ? 'text-warning' : ''}"
      aria-pressed={p.preset.favorite}
      aria-label={p.preset.favorite ? t('actions.unfavorite') : t('actions.favorite')}
      title={p.preset.favorite ? t('actions.unfavorite') : t('actions.favorite')}
      onclick={p.onfavorite}
    >
      <Star size={16} fill={p.preset.favorite ? 'currentColor' : 'none'} />
    </button>
  </div>

  <div class="flex min-h-5 flex-wrap gap-1.5">
    {#if p.active}
      <span class="rounded-full bg-accent-fill px-2 py-0.5 text-xs font-medium text-on-accent"
        >{t('actions.active')}</span
      >
    {/if}
    {#if p.preset.builtinStatus === 'original'}
      <span class="rounded-full bg-surface-3 px-2 py-0.5 text-xs text-ink-muted">{t('library.original')}</span
      >
    {:else if p.preset.builtinStatus === 'modified'}
      <span class="rounded-full bg-warning-soft px-2 py-0.5 text-xs text-ink">{t('library.modified')}</span>
    {:else if p.preset.builtinStatus === 'updateAvailable'}
      <span class="rounded-full bg-accent-soft px-2 py-0.5 text-xs text-ink"
        >{t('library.updateAvailable')}</span
      >
    {/if}
    {#each p.preset.tags as tag (tag)}
      <span class="rounded-full border border-line px-2 py-0.5 text-xs text-ink-muted">#{tag}</span>
    {/each}
  </div>

  <div class="mt-auto flex items-center gap-1">
    <button
      type="button"
      class="pf-btn {p.active ? 'pf-btn-secondary' : 'pf-btn-primary'} mr-auto"
      disabled={p.active}
      onclick={p.onactivate}
    >
      <Play size={14} aria-hidden="true" />{p.active ? t('actions.active') : t('actions.activate')}
    </button>
    <button
      type="button"
      class="pf-icon-btn"
      aria-label={t('actions.edit')}
      title={t('actions.edit')}
      onclick={p.onedit}><Pencil size={15} /></button
    >
    <button
      type="button"
      class="pf-icon-btn"
      aria-label={t('actions.duplicate')}
      title="{t('actions.duplicate')} (Ctrl+D)"
      onclick={p.onduplicate}><Copy size={15} /></button
    >
    <button
      type="button"
      class="pf-icon-btn"
      aria-label={t('actions.export')}
      title={t('actions.export')}
      onclick={p.onexport}><Download size={15} /></button
    >
    {#if p.preset.builtinStatus === 'modified' || p.preset.builtinStatus === 'updateAvailable'}
      <button
        type="button"
        class="pf-icon-btn"
        aria-label={t('actions.reset')}
        title={t('actions.reset')}
        onclick={p.onreset}><RotateCcw size={15} /></button
      >
    {/if}
    <button
      type="button"
      class="pf-icon-btn hover:text-danger"
      aria-label={t('actions.delete')}
      title="{t('actions.delete')} ({t('library.deleteKey')})"
      onclick={p.ondelete}><Trash size={15} /></button
    >
  </div>
</li>
