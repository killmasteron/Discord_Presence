<script lang="ts">
  interface Props {
    checked: boolean;
    label: string;
    /** Oculta la etiqueta (queda como nombre accesible). */
    hideLabel?: boolean;
    disabled?: boolean;
    id?: string;
    onchange: (checked: boolean) => void;
  }

  let { checked, label, hideLabel = false, disabled = false, id, onchange }: Props = $props();
</script>

<button
  type="button"
  role="switch"
  {id}
  aria-checked={checked}
  aria-label={hideLabel ? label : undefined}
  {disabled}
  class="group inline-flex items-center gap-2.5 text-sm disabled:opacity-50"
  onclick={() => {
    onchange(!checked);
  }}
>
  <span
    class="relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors duration-150
      {checked ? 'border-accent-fill bg-accent-fill' : 'border-line-strong bg-surface-3'}"
    aria-hidden="true"
  >
    <span
      class="absolute size-3.5 rounded-full shadow-1 transition-transform duration-150
        {checked ? 'translate-x-[17px] bg-(--on-accent)' : 'translate-x-[2px] bg-white'}"
    ></span>
  </span>
  {#if !hideLabel}<span class="text-left">{label}</span>{/if}
</button>
