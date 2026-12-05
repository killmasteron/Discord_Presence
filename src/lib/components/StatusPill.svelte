<script lang="ts">
  import { formatDuration, t } from '../i18n/index.svelte';
  import { app } from '../stores/app.svelte';
  import { describeStatus } from '../status';

  const line = $derived(describeStatus(app.status, app.snapshot?.state.paused ?? false));

  // Cuenta atrás de la rotación: un tic por segundo solo mientras hay rotación en marcha.
  let now = $state(Date.now());
  const nextAt = $derived(app.snapshot?.state.paused ? null : (app.status?.rotationNextAt ?? null));
  $effect(() => {
    if (nextAt === null) return;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  });
  const rotation = $derived(
    nextAt === null ? null : t('status.nextRotation', { time: formatDuration(Math.max(0, nextAt - now)) }),
  );
  const DOT = {
    neutral: 'bg-ink-faint',
    success: 'bg-success',
    warning: 'bg-warning',
    danger: 'bg-danger',
    progress: 'bg-info animate-pulse',
  };
</script>

<!-- Solo el estado es región viva; el detalle (p. ej. la cuenta atrás) no se anuncia. -->
<div class="flex min-w-0 items-start gap-2">
  <span class="mt-1.5 size-2 shrink-0 rounded-full {DOT[line.tone]}" aria-hidden="true"></span>
  <div class="min-w-0">
    <p class="truncate text-sm font-medium" role="status">{line.label}</p>
    {#if line.detail}<p class="truncate text-xs text-ink-faint">{line.detail}</p>{/if}
    {#if rotation}<p class="truncate text-xs text-ink-faint">{rotation}</p>{/if}
  </div>
</div>
