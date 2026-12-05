<script lang="ts">
  import type { Snippet } from 'svelte';

  import type { IssueView } from '../bindings/IssueView';
  import { issueText } from '../status';

  interface Props {
    id: string;
    label: string;
    hint?: string | undefined;
    issues?: IssueView[];
    extra?: string[];
    children: Snippet;
    /** Control a la derecha de la etiqueta (p. ej. el interruptor «enviar»). */
    aside?: Snippet;
  }

  let { id, label, hint, issues = [], extra = [], children, aside }: Props = $props();
</script>

<div class="flex flex-col gap-1.5">
  <div class="flex min-h-5 items-center justify-between gap-3">
    <label for={id} class="pf-label">{label}</label>
    {@render aside?.()}
  </div>
  {@render children()}
  {#if hint}<p id="{id}-hint" class="pf-hint">{hint}</p>{/if}
  <!-- Siempre presente: los `aria-describedby` apuntan aquí y la región viva ya existe
       cuando aparece el primer problema. Vacía, anula el hueco del contenedor. -->
  <ul
    id="{id}-issues"
    class="flex flex-col gap-0.5 text-xs {issues.length + extra.length === 0 ? '-mt-1.5' : ''}"
    aria-live="polite"
  >
    {#each issues as issue (issue.code + issue.field)}
      <li class={issue.error ? 'text-danger' : 'text-warning'}>{issueText(issue)}</li>
    {/each}
    {#each extra as text (text)}
      <li class="text-warning">{text}</li>
    {/each}
  </ul>
</div>
