<script lang="ts">
  // Importación por icono (D-020): no se procesa la librería entera.
  import Copy from '@lucide/svelte/icons/copy';
  import Minus from '@lucide/svelte/icons/minus';
  import Square from '@lucide/svelte/icons/square';
  import X from '@lucide/svelte/icons/x';

  import { call } from '../api/tauri';

  interface Props {
    title: string;
  }

  let { title }: Props = $props();
  let maximized = $state(false);

  async function toggleMaximize(): Promise<void> {
    await call('window_toggle_maximize');
    maximized = !maximized;
  }
</script>

<header
  class="flex h-10 shrink-0 items-center border-b border-line bg-surface-1/80 pl-3"
  data-tauri-drag-region
>
  <span class="pointer-events-none flex items-center gap-2 text-[13px] font-medium text-ink-muted">
    <span class="size-2.5 rounded-full bg-linear-to-br from-accent to-accent-2"></span>
    {title}
  </span>

  <div class="ml-auto flex h-full">
    <button
      type="button"
      class="grid h-full w-11 place-items-center text-ink-muted transition-colors hover:bg-surface-2 hover:text-ink"
      aria-label="Minimizar"
      onclick={() => call('window_minimize')}
    >
      <Minus size={15} strokeWidth={1.75} />
    </button>
    <button
      type="button"
      class="grid h-full w-11 place-items-center text-ink-muted transition-colors hover:bg-surface-2 hover:text-ink"
      aria-label={maximized ? 'Restaurar' : 'Maximizar'}
      onclick={toggleMaximize}
    >
      {#if maximized}
        <Copy size={13} strokeWidth={1.75} />
      {:else}
        <Square size={12} strokeWidth={1.75} />
      {/if}
    </button>
    <button
      type="button"
      class="grid h-full w-11 place-items-center text-ink-muted transition-colors hover:bg-danger hover:text-white"
      aria-label="Cerrar"
      onclick={() => call('window_close')}
    >
      <X size={16} strokeWidth={1.75} />
    </button>
  </div>
</header>
