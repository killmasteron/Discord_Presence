<script lang="ts">
  import type { Snippet } from 'svelte';
  import { onMount } from 'svelte';

  interface Props {
    label: string;
    onclose: () => void;
    children: Snippet;
    width?: string;
    /** Posición: centrado o arriba (paleta). */
    top?: boolean;
    /** `alertdialog` para confirmaciones: se lee también la descripción. */
    role?: 'dialog' | 'alertdialog';
    /** Id del texto que describe el diálogo. */
    describedby?: string | undefined;
    /** Si Escape y el clic fuera lo cierran. */
    dismissible?: boolean;
  }

  let {
    label,
    onclose,
    children,
    width = 'max-w-md',
    top = false,
    role = 'dialog',
    describedby,
    dismissible = true,
  }: Props = $props();
  let panel = $state<HTMLDivElement>();

  const FOCUSABLE =
    'button:not([disabled]), [href], input:not([disabled]), select, textarea, [tabindex]:not([tabindex="-1"])';

  onMount(() => {
    const previous = document.activeElement as HTMLElement | null;
    const first =
      panel?.querySelector<HTMLElement>('[data-autofocus]') ?? panel?.querySelector<HTMLElement>(FOCUSABLE);
    first?.focus();
    return () => previous?.focus();
  });

  function keydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.stopPropagation();
      if (dismissible) onclose();
      return;
    }
    if (event.key !== 'Tab' || !panel) return;
    // Trampa de foco: Tab no sale del diálogo.
    const items = [...panel.querySelectorAll<HTMLElement>(FOCUSABLE)];
    const first = items[0];
    const last = items.at(-1);
    if (!first || !last) return;
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }
</script>

<div
  class="pf-anim-fade fixed inset-0 z-40 flex justify-center bg-(--overlay) p-6 {top
    ? 'items-start pt-[12vh]'
    : 'items-center'}"
  role="presentation"
  onmousedown={(e) => {
    if (dismissible && e.target === e.currentTarget) onclose();
  }}
>
  <div
    bind:this={panel}
    {role}
    aria-modal="true"
    aria-label={label}
    aria-describedby={describedby}
    tabindex="-1"
    class="pf-card pf-anim-pop w-full {width} overflow-hidden shadow-3"
    onkeydown={keydown}
  >
    {@render children()}
  </div>
</div>
