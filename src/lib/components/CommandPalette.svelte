<script lang="ts">
  import { api } from '../api';
  import { normalize } from '../presets';
  import { type Key, t } from '../i18n/index.svelte';
  import { app, attempt } from '../stores/app.svelte';
  import { ui, type View, VIEWS } from '../stores/ui.svelte';
  import Modal from './Modal.svelte';

  interface Command {
    id: string;
    group: 'groupViews' | 'groupActions' | 'groupPresets';
    label: string;
    run: () => unknown;
  }

  let query = $state('');
  let index = $state(0);

  const VIEW_KEY: Record<View, Key> = {
    library: 'nav.library',
    editor: 'nav.editor',
    automation: 'nav.automation',
    settings: 'nav.settings',
    security: 'nav.security',
  };

  const commands = $derived.by((): Command[] => {
    const paused = app.snapshot?.state.paused ?? false;
    // Como la barra lateral: «Siguiente» solo en automático y «Desactivar» solo con un
    // preset manual activo (en automático, desactivar no tendría efecto visible).
    const automatic = app.snapshot?.state.mode === 'automatic';
    const manual = !automatic && Boolean(app.snapshot?.state.manualPreset);
    const theme = app.config ? ui.resolvedTheme(app.config.theme) : 'dark';
    const list: Command[] = [
      ...VIEWS.map((view) => ({
        id: `view:${view}`,
        group: 'groupViews' as const,
        label: t('palette.goTo', { view: t(VIEW_KEY[view]) }),
        run: () => {
          ui.open(view);
        },
      })),
      {
        id: 'pause',
        group: 'groupActions',
        label: paused ? t('actions.resume') : t('actions.pause'),
        run: () => attempt(paused ? api.resume : api.pause),
      },
      ...(automatic
        ? [
            {
              id: 'next',
              group: 'groupActions' as const,
              label: t('actions.next'),
              run: () => attempt(api.next),
            },
          ]
        : []),
      ...(manual
        ? [
            {
              id: 'deactivate',
              group: 'groupActions' as const,
              label: t('actions.deactivate'),
              run: () => attempt(api.deactivate),
            },
          ]
        : []),
      {
        id: 'theme',
        group: 'groupActions',
        label: t('palette.toggleTheme'),
        run: () => app.updateConfig({ theme: theme === 'dark' ? 'light' : 'dark' }),
      },
      { id: 'import', group: 'groupActions', label: t('actions.import'), run: () => attempt(api.import) },
      {
        id: 'quit',
        group: 'groupActions',
        label: t('actions.quit'),
        run: async () => {
          await ui.flushEditor?.();
          await attempt(api.quit);
        },
      },
    ];
    for (const preset of app.presets) {
      list.push(
        {
          id: `activate:${preset.id}`,
          group: 'groupPresets',
          label: t('palette.activatePreset', { title: preset.title }),
          run: async () => {
            // Si se está editando ese preset, se activa con lo último que se escribió.
            await ui.flushEditor?.();
            await attempt(() => api.activate(preset.id));
          },
        },
        {
          id: `edit:${preset.id}`,
          group: 'groupPresets',
          label: t('palette.editPreset', { title: preset.title }),
          run: () => {
            ui.edit(preset.id);
          },
        },
      );
    }
    return list;
  });

  const results = $derived.by(() => {
    const words = normalize(query).split(/\s+/).filter(Boolean);
    return commands.filter((c) => words.every((w) => normalize(c.label).includes(w))).slice(0, 40);
  });

  function close(): void {
    ui.paletteOpen = false;
  }

  function run(command: Command | undefined): void {
    if (!command) return;
    close();
    void command.run();
  }

  // Siempre dentro de la lista actual (que cambia al escribir o si cambian los presets).
  const active = $derived(results.length === 0 ? -1 : Math.min(index, results.length - 1));
  const groups = $derived.by(() => {
    const out: { group: Command['group']; items: { command: Command; i: number }[] }[] = [];
    results.forEach((command, i) => {
      const last = out.at(-1);
      if (last?.group === command.group) last.items.push({ command, i });
      else out.push({ group: command.group, items: [{ command, i }] });
    });
    return out;
  });

  function keydown(event: KeyboardEvent): void {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      index = Math.max(0, Math.min(active + 1, results.length - 1));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      index = Math.max(active - 1, 0);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      run(results[active]);
    }
  }

  $effect(() => {
    document.getElementById(`pal-${String(active)}`)?.scrollIntoView({ block: 'nearest' });
  });
</script>

<Modal label={t('palette.title')} onclose={close} width="max-w-lg" top>
  <input
    data-autofocus
    class="w-full border-b border-line bg-transparent px-4 py-3.5 text-md outline-none placeholder:text-ink-faint"
    placeholder={t('palette.placeholder')}
    aria-label={t('palette.placeholder')}
    role="combobox"
    aria-expanded="true"
    aria-controls="palette-list"
    aria-activedescendant={active >= 0 ? `pal-${String(active)}` : undefined}
    bind:value={query}
    oninput={() => (index = 0)}
    onkeydown={keydown}
  />
  <div
    id="palette-list"
    role="listbox"
    aria-label={t('palette.title')}
    class="max-h-[50vh] overflow-y-auto p-1.5"
  >
    {#each groups as g (g.group)}
      <div role="group" aria-labelledby="pal-group-{g.group}">
        <div id="pal-group-{g.group}" class="px-2.5 pt-2 pb-1 text-xs font-medium text-ink-faint">
          {t(`palette.${g.group}`)}
        </div>
        {#each g.items as { command, i } (command.id)}
          <div
            id="pal-{String(i)}"
            role="option"
            tabindex="-1"
            aria-selected={i === active}
            class="cursor-pointer truncate rounded-md px-2.5 py-2 text-sm {i === active
              ? 'bg-accent-soft text-ink'
              : 'text-ink-muted'}"
            onmousemove={() => (index = i)}
            onclick={() => {
              run(command);
            }}
            onkeydown={() => {}}
          >
            {command.label}
          </div>
        {/each}
      </div>
    {/each}
  </div>
  {#if results.length === 0}
    <p class="px-3 py-6 text-center text-sm text-ink-faint">{t('palette.empty')}</p>
  {/if}
</Modal>
