<script lang="ts">
  // Importación por icono (D-020): no se procesa la librería entera.
  import Copy from '@lucide/svelte/icons/copy';
  import Minus from '@lucide/svelte/icons/minus';
  import Square from '@lucide/svelte/icons/square';
  import X from '@lucide/svelte/icons/x';

  import { api } from '../api';
  import { t } from '../i18n/index.svelte';
  import { attempt } from '../stores/app.svelte';
  import { ui } from '../stores/ui.svelte';

  // Ventana sin marco: maximizada = ocupa toda el área de trabajo. Se recalcula con cada
  // redimensionado, así sigue también al doble clic, Win+↑ o Snap.
  const isMaximized = (): boolean =>
    window.innerWidth >= screen.availWidth - 1 && window.innerHeight >= screen.availHeight - 1;
  let maximized = $state(isMaximized());

  $effect(() => {
    const update = (): void => {
      maximized = isMaximized();
    };
    window.addEventListener('resize', update);
    return () => {
      window.removeEventListener('resize', update);
    };
  });
</script>

<header
  class="flex h-10 shrink-0 items-center border-b border-line bg-surface-1/70 pl-3"
  data-tauri-drag-region
>
  <span class="pointer-events-none flex items-center gap-2 text-[13px] font-medium text-ink-muted">
    <span class="size-2.5 rounded-full bg-linear-to-br from-accent to-accent-strong" aria-hidden="true"
    ></span>
    {t('app.name')}
  </span>

  <div class="ml-auto flex h-full">
    <button
      type="button"
      class="grid h-full w-11 place-items-center text-ink-muted transition-colors hover:bg-surface-2 hover:text-ink"
      aria-label={t('window.minimize')}
      title={t('window.minimize')}
      onclick={() => attempt(api.minimize)}
    >
      <Minus size={15} strokeWidth={1.75} />
    </button>
    <button
      type="button"
      class="grid h-full w-11 place-items-center text-ink-muted transition-colors hover:bg-surface-2 hover:text-ink"
      aria-label={maximized ? t('window.restore') : t('window.maximize')}
      title={maximized ? t('window.restore') : t('window.maximize')}
      onclick={() => attempt(api.toggleMaximize)}
    >
      {#if maximized}
        <Copy size={13} strokeWidth={1.75} />
      {:else}
        <Square size={12} strokeWidth={1.75} />
      {/if}
    </button>
    <button
      type="button"
      class="grid h-full w-11 place-items-center text-ink-muted transition-colors hover:bg-(--danger-fill) hover:text-white"
      aria-label={t('window.close')}
      title={t('window.close')}
      onclick={async () => {
        // Cerrar destruye la WebView: antes se guarda lo pendiente del editor.
        await ui.flushEditor?.();
        await attempt(api.close);
      }}
    >
      <X size={16} strokeWidth={1.75} />
    </button>
  </div>
</header>
