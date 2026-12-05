<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';
  import X from '@lucide/svelte/icons/x';

  import { i18n, t } from '../i18n/index.svelte';
  import { app } from '../stores/app.svelte';
  import { LIMITS } from '../status';

  const params = $derived({
    max: LIMITS.maxPerWindow,
    window: LIMITS.windowSecs,
    spacing: LIMITS.backgroundSpacingSecs,
    dir: app.snapshot?.dataDir ?? '',
  });
</script>

<div class="h-full overflow-y-auto px-8 pt-7 pb-10">
  <header class="mb-6 flex items-center gap-3">
    <div class="grid size-10 place-items-center rounded-xl bg-success-soft text-success">
      <ShieldCheck size={20} aria-hidden="true" />
    </div>
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">{t('security.title')}</h1>
      <p class="text-sm text-ink-muted">{t('security.subtitle')}</p>
    </div>
  </header>

  <div class="grid max-w-4xl grid-cols-2 gap-4">
    <section class="pf-card p-5" aria-labelledby="sec-does">
      <h2 id="sec-does" class="mb-3 font-semibold">{t('security.does')}</h2>
      <ul class="flex flex-col gap-3">
        {#each i18n.list('security.doesItems', params) as item (item)}
          <li class="flex gap-2.5 text-sm">
            <Check size={16} class="mt-0.5 shrink-0 text-success" aria-hidden="true" />
            <span class="select-text">{item}</span>
          </li>
        {/each}
      </ul>
    </section>
    <section class="pf-card p-5" aria-labelledby="sec-never">
      <h2 id="sec-never" class="mb-3 font-semibold">{t('security.never')}</h2>
      <ul class="flex flex-col gap-3">
        {#each i18n.list('security.neverItems') as item (item)}
          <li class="flex gap-2.5 text-sm">
            <X size={16} class="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
            <span>{item}</span>
          </li>
        {/each}
      </ul>
    </section>
    <section class="pf-card col-span-2 p-5" aria-labelledby="sec-risk">
      <h2 id="sec-risk" class="mb-2 font-semibold">{t('security.risk')}</h2>
      <p class="text-sm text-ink-muted">{t('security.riskBody')}</p>
      <p class="mt-3 text-sm">
        <span class="font-medium">{t('security.limiter')}:</span>
        <span class="text-ink-muted">{t('security.limiterValue', params)}</span>
      </p>
    </section>
  </div>
</div>
