<script lang="ts">
  import { onMount } from 'svelte';

  import { call } from './lib/api/tauri';
  import TitleBar from './lib/components/TitleBar.svelte';

  onMount(() => {
    // Mostrar la ventana tras el primer fotograma pintado (evita el destello blanco).
    requestAnimationFrame(() => {
      void call('ui_ready');
    });
  });
</script>

<div class="flex h-full flex-col">
  <TitleBar title="PresenceForge" />

  <main class="grid flex-1 place-items-center p-8">
    <section class="max-w-md rounded-(--radius-card) border border-line bg-surface-1 p-8 text-center">
      <h1 class="text-xl font-semibold tracking-tight">PresenceForge</h1>
      <p class="mt-2 text-ink-muted">
        Esqueleto de la aplicación. La biblioteca de presencias, el editor y la conexión con Discord llegan en
        las próximas fases.
      </p>
    </section>
  </main>
</div>
