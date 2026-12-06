<script lang="ts">
  import Library from '@lucide/svelte/icons/library';
  import Pause from '@lucide/svelte/icons/pause';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Play from '@lucide/svelte/icons/play';
  import Repeat from '@lucide/svelte/icons/repeat';
  import Search from '@lucide/svelte/icons/search';
  import Settings from '@lucide/svelte/icons/settings';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import SkipForward from '@lucide/svelte/icons/skip-forward';
  import CircleStop from '@lucide/svelte/icons/circle-stop';
  import Workflow from '@lucide/svelte/icons/workflow';

  import { api } from '../api';
  import { type Key, t } from '../i18n/index.svelte';
  import { app, attempt } from '../stores/app.svelte';
  import { toasts } from '../stores/toasts.svelte';
  import { ui, type View } from '../stores/ui.svelte';
  import StatusPill from './StatusPill.svelte';

  const NAV: { view: View; key: Key; icon: typeof Library }[] = [
    { view: 'library', key: 'nav.library', icon: Library },
    { view: 'editor', key: 'nav.editor', icon: Pencil },
    { view: 'automation', key: 'nav.automation', icon: Workflow },
    { view: 'settings', key: 'nav.settings', icon: Settings },
    { view: 'security', key: 'nav.security', icon: ShieldCheck },
  ];

  const SOURCE: Record<string, Key> = {
    manual: 'status.sourceManual',
    process: 'status.sourceProcess',
    schedule: 'status.sourceSchedule',
    rotation: 'status.sourceRotation',
  };

  const paused = $derived(app.snapshot?.state.paused ?? false);
  const effective = $derived(app.status?.effective ?? null);
  const shown = $derived(app.preset(effective?.id));
  const automatic = $derived(app.snapshot?.state.mode === 'automatic');

  async function toggleRotation(): Promise<void> {
    if ((await app.setRotation(!app.rotating)) !== 'empty') return;
    ui.open('automation');
    toasts.push('info', t('status.rotationEmpty'));
  }
</script>

<aside class="flex w-[220px] shrink-0 flex-col gap-1 border-r border-line bg-surface-1/60 p-3">
  <button
    type="button"
    class="mb-2 flex h-8 items-center gap-2 rounded-md border border-line bg-surface-0 px-2.5 text-sm text-ink-faint transition-colors hover:border-line-strong hover:text-ink-muted"
    onclick={() => (ui.paletteOpen = true)}
  >
    <Search size={14} aria-hidden="true" />
    <span class="min-w-0 flex-1 truncate text-left">{t('nav.palette')}</span>
    <kbd class="pf-kbd">Ctrl K</kbd>
  </button>

  <nav aria-label={t('nav.label')} class="flex flex-col gap-0.5">
    {#each NAV as item (item.view)}
      {@const Icon = item.icon}
      <button
        type="button"
        aria-current={ui.view === item.view ? 'page' : undefined}
        class="flex h-9 items-center gap-2.5 rounded-md px-2.5 text-sm font-medium transition-colors
          {ui.view === item.view
          ? 'bg-accent-soft text-ink'
          : 'text-ink-muted hover:bg-surface-2 hover:text-ink'}"
        onclick={() => {
          ui.open(item.view);
        }}
      >
        <Icon size={16} class={ui.view === item.view ? 'text-accent-ink' : ''} aria-hidden="true" />
        {t(item.key)}
      </button>
    {/each}
  </nav>

  <section class="pf-card mt-auto flex flex-col gap-3 p-3" aria-label={t('status.effective')}>
    <StatusPill />
    {#if shown && effective}
      <div class="min-w-0 border-t border-line pt-2.5">
        <p class="text-xs text-ink-faint">
          {t('status.effective')} · {t(SOURCE[effective.source] ?? 'status.sourceManual')}
        </p>
        <p class="truncate text-sm font-medium">{shown.title}</p>
        {#if effective.errors.some((e) => e.error)}
          <p class="text-xs text-danger">{t('status.notSent')}</p>
        {/if}
      </div>
    {/if}
    {#if app.status?.rejection}
      <p class="text-xs text-danger">{t('status.rejected', { message: app.status.rejection })}</p>
    {/if}
    <div class="flex gap-1">
      <button
        type="button"
        class="pf-btn pf-btn-secondary flex-1 px-2"
        onclick={() => attempt(paused ? api.resume : api.pause)}
      >
        {#if paused}<Play size={14} aria-hidden="true" />{t('actions.resume')}{:else}<Pause
            size={14}
            aria-hidden="true"
          />{t('actions.pause')}{/if}
      </button>
      <button
        type="button"
        class="pf-icon-btn {app.rotating ? 'bg-accent-soft text-accent-ink' : ''}"
        aria-pressed={app.rotating}
        aria-label={t(app.rotating ? 'actions.rotationStop' : 'actions.rotationStart')}
        title={t(app.rotating ? 'actions.rotationStop' : 'actions.rotationStart')}
        onclick={() => void toggleRotation()}><Repeat size={15} /></button
      >
      {#if automatic}
        <button
          type="button"
          class="pf-icon-btn"
          aria-label={t('actions.next')}
          title={t('actions.next')}
          onclick={() => attempt(api.next)}><SkipForward size={15} /></button
        >
      {:else if app.snapshot?.state.manualPreset}
        <button
          type="button"
          class="pf-icon-btn"
          aria-label={t('actions.deactivate')}
          title={t('actions.deactivate')}
          onclick={() => attempt(api.deactivate)}><CircleStop size={15} /></button
        >
      {/if}
    </div>
  </section>
</aside>
