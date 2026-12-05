<script lang="ts">
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import Info from '@lucide/svelte/icons/info';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import X from '@lucide/svelte/icons/x';

  import { t } from '../i18n/index.svelte';
  import { toasts } from '../stores/toasts.svelte';

  const ICONS = { info: Info, success: CircleCheck, warning: TriangleAlert, error: CircleAlert };
  const TONE = { info: 'text-info', success: 'text-success', warning: 'text-warning', error: 'text-danger' };
</script>

<!-- Región viva permanente: los avisos que se añaden dentro se anuncian de forma fiable. -->
<section
  aria-label={t('toasts.region')}
  aria-live="polite"
  aria-relevant="additions"
  onmouseenter={() => {
    toasts.pause();
  }}
  onmouseleave={() => {
    toasts.resume();
  }}
  onfocusin={() => {
    toasts.pause();
  }}
  onfocusout={(e) => {
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) toasts.resume();
  }}
  class="pointer-events-none fixed right-4 bottom-4 z-50 flex w-[340px] flex-col gap-2"
>
  {#each toasts.items as toast (toast.id)}
    {@const Icon = ICONS[toast.level]}
    <div
      role={toast.level === 'error' ? 'alert' : undefined}
      class="pf-card pf-anim-pop pointer-events-auto flex items-start gap-2.5 p-3 shadow-2"
    >
      <Icon size={17} class="mt-px shrink-0 {TONE[toast.level]}" aria-hidden="true" />
      <p class="flex-1 text-sm">{toast.message}</p>
      {#if toast.action}
        {@const action = toast.action}
        <button
          type="button"
          class="pf-btn pf-btn-secondary min-h-7 px-2"
          onclick={() => {
            action.run();
            toasts.dismiss(toast.id);
          }}>{action.label}</button
        >
      {/if}
      <button
        type="button"
        class="pf-icon-btn size-6"
        aria-label={t('toasts.dismiss')}
        onclick={() => {
          toasts.dismiss(toast.id);
        }}
      >
        <X size={14} />
      </button>
    </div>
  {/each}
</section>
