<script lang="ts">
  import { onMount } from 'svelte';

  import { api } from './lib/api';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import ConfirmDialog from './lib/components/ConfirmDialog.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import TitleBar from './lib/components/TitleBar.svelte';
  import Toasts from './lib/components/Toasts.svelte';
  import { i18n, t } from './lib/i18n/index.svelte';
  import { app, attempt } from './lib/stores/app.svelte';
  import { applyAppearance, ui } from './lib/stores/ui.svelte';
  import { createPreset, duplicatePreset } from './lib/views/actions.svelte';
  import AppIdWizard from './lib/views/AppIdWizard.svelte';
  import AutomationView from './lib/views/AutomationView.svelte';
  import EditorView from './lib/views/EditorView.svelte';
  import LibraryView from './lib/views/LibraryView.svelte';
  import Onboarding from './lib/views/Onboarding.svelte';
  import SecurityView from './lib/views/SecurityView.svelte';
  import SettingsView from './lib/views/SettingsView.svelte';

  let shown = false;

  onMount(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    ui.systemDark = media.matches;
    const onScheme = (e: MediaQueryListEvent) => {
      ui.systemDark = e.matches;
    };
    media.addEventListener('change', onScheme);
    void app.init();
    return () => {
      media.removeEventListener('change', onScheme);
      app.dispose();
    };
  });

  // Tema, acento, Mica e idioma siguen a la configuración.
  $effect(() => {
    const config = app.config;
    if (!config) return;
    applyAppearance(ui.resolvedTheme(config.theme), config.accent, app.info?.mica ?? false);
  });
  $effect(() => {
    i18n.lang = app.lang;
    document.documentElement.lang = app.lang;
  });

  // La ventana se muestra tras el primer fotograma ya pintado (sin destello blanco).
  $effect(() => {
    if (shown || (!app.ready && !app.loadError)) return;
    shown = true;
    requestAnimationFrame(() => {
      void api.uiReady();
    });
  });

  const isTextField = (target: EventTarget | null) =>
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      target instanceof HTMLTextAreaElement ||
      (target instanceof HTMLInputElement &&
        !['checkbox', 'radio', 'button', 'color'].includes(target.type)));

  async function undoRedo(redo: boolean): Promise<void> {
    await ui.flushEditor?.();
    await attempt(redo ? api.redo : api.undo);
  }

  function keydown(event: KeyboardEvent): void {
    if (!app.ready || !(event.ctrlKey || event.metaKey) || event.altKey) return;
    const key = event.key.toLowerCase();
    const modal = ui.confirmRequest !== null || ui.wizardOpen || !app.config?.onboardingDone;
    if (key === 'k') {
      event.preventDefault();
      if (!modal) ui.paletteOpen = !ui.paletteOpen;
      return;
    }
    if (modal || ui.paletteOpen) return;
    if (key === 's') {
      event.preventDefault();
      void ui.flushEditor?.();
    } else if (key === 'n') {
      event.preventDefault();
      void createPreset();
    } else if (key === 'd' && ui.selectedId) {
      event.preventDefault();
      void duplicatePreset(ui.selectedId);
    } else if ((key === 'z' || key === 'y') && !isTextField(event.target)) {
      // Dentro de un campo de texto se deja el deshacer nativo del campo.
      event.preventDefault();
      void undoRedo(key === 'y' || event.shiftKey);
    }
  }

  const modalOpen = $derived(
    ui.paletteOpen ||
      ui.wizardOpen ||
      ui.confirmRequest !== null ||
      (app.ready && app.config?.onboardingDone === false),
  );

  const VIEWS = {
    library: LibraryView,
    editor: EditorView,
    automation: AutomationView,
    settings: SettingsView,
    security: SecurityView,
  };
  const View = $derived(VIEWS[ui.view]);
</script>

<svelte:window
  onkeydown={keydown}
  oncontextmenu={(e: MouseEvent) => {
    // Sin el menú del navegador (Recargar, Inspeccionar…) salvo en campos de texto.
    if (!isTextField(e.target)) e.preventDefault();
  }}
/>

<!-- Con un diálogo abierto, el resto queda inerte (ni foco ni lector de pantalla). -->
<div class="flex h-full flex-col" inert={modalOpen}>
  <TitleBar />
  {#if app.ready}
    <div class="flex min-h-0 flex-1">
      <Sidebar />
      <main class="min-w-0 flex-1">
        <View />
      </main>
    </div>
  {:else if app.loadError}
    <div class="grid flex-1 place-items-center p-8">
      <div class="pf-card max-w-md p-6 text-center" role="alert">
        <p class="font-semibold">{t('toasts.error', { message: app.loadError })}</p>
      </div>
    </div>
  {:else}
    <div class="flex flex-1" aria-busy="true">
      <div class="w-[220px] border-r border-line p-3"><div class="pf-skeleton h-8"></div></div>
      <div class="grid flex-1 grid-cols-3 content-start gap-3 p-8">
        {#each [1, 2, 3, 4, 5, 6] as n (n)}<div class="pf-skeleton h-36"></div>{/each}
      </div>
    </div>
  {/if}
</div>

{#if app.ready && app.config && !app.config.onboardingDone}<Onboarding />{/if}
{#if ui.paletteOpen}<CommandPalette />{/if}
{#if ui.wizardOpen}<AppIdWizard />{/if}
<ConfirmDialog />
<Toasts />
