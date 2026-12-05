<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    body: string;
    icon?: Snippet;
    children?: Snippet;
  }

  let { title, body, icon, children }: Props = $props();
</script>

<div class="pf-anim-fade mx-auto flex max-w-sm flex-col items-center gap-3 py-16 text-center">
  {#if icon}
    <div class="grid size-12 place-items-center rounded-2xl bg-accent-soft text-accent-ink">
      {@render icon()}
    </div>
  {/if}
  <h2 class="text-lg font-semibold">{title}</h2>
  <p class="text-sm text-ink-muted">{body}</p>
  {#if children}<div class="mt-2 flex gap-2">{@render children()}</div>{/if}
</div>
