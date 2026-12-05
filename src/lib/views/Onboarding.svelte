<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import ShieldCheck from '@lucide/svelte/icons/shield-check';

  import { api } from '../api';
  import Modal from '../components/Modal.svelte';
  import { t } from '../i18n/index.svelte';
  import { app, attempt } from '../stores/app.svelte';
  import { ui } from '../stores/ui.svelte';
  import { isAppId } from '../status';

  let step = $state(1);
  let appId = $state(app.config?.appId ?? '');
  let chosen = $state<string | null>(null);
  const appIdValid = $derived(isAppId(appId.trim()));
  const choices = $derived(app.presets.slice(0, 6));
  let body = $state<HTMLDivElement>();

  // El asistente del Application ID guarda en la configuración: se recoge al cerrarlo.
  let wizardWasOpen = false;
  $effect(() => {
    const open = ui.wizardOpen;
    if (wizardWasOpen && !open && app.config?.appId) appId = app.config.appId;
    wizardWasOpen = open;
  });

  // Al cambiar de paso, el foco va al campo del paso o a su título.
  let shownStep = 1;
  $effect(() => {
    if (step === shownStep || !body) return;
    shownStep = step;
    (body.querySelector<HTMLElement>('[data-autofocus]') ?? body.querySelector<HTMLElement>('h2'))?.focus();
  });

  /** Radiogroup con flechas (WAI-ARIA): mueve la selección y el foco. */
  function radioKey(event: KeyboardEvent, index: number): void {
    const delta = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (delta === undefined || choices.length === 0) return;
    event.preventDefault();
    const nextIndex = (index + delta + choices.length) % choices.length;
    chosen = choices[nextIndex]?.id ?? null;
    const group = (event.currentTarget as HTMLElement).parentElement;
    group?.querySelectorAll<HTMLElement>('[role="radio"]')[nextIndex]?.focus();
  }

  async function finish(activate: boolean): Promise<void> {
    const patch = appIdValid ? { appId: appId.trim(), onboardingDone: true } : { onboardingDone: true };
    await app.updateConfig(patch);
    const id = chosen;
    if (activate && id) await attempt(() => api.activate(id));
  }

  function next(): void {
    if (step < 3) step++;
    else void finish(true);
  }
</script>

<!-- Escape no cierra: la única salida es «Omitir», explícita. -->
<Modal
  label={t('onboarding.step', { n: step })}
  onclose={() => finish(false)}
  dismissible={false}
  width="max-w-xl"
>
  <div class="flex flex-col gap-5 p-7" bind:this={body}>
    <p class="text-xs font-medium text-ink-faint">{t('onboarding.step', { n: step })}</p>
    {#if step === 1}
      <h2 class="text-xl font-semibold tracking-tight outline-none" tabindex="-1">
        {t('onboarding.welcomeTitle')}
      </h2>
      <p class="text-sm text-ink-muted">{t('onboarding.welcomeBody')}</p>
      <p class="flex items-center gap-2 rounded-md bg-success-soft p-3 text-sm">
        <ShieldCheck size={17} class="shrink-0 text-success" aria-hidden="true" />{t(
          'onboarding.welcomeSafe',
        )}
      </p>
    {:else if step === 2}
      <h2 class="text-xl font-semibold tracking-tight outline-none" tabindex="-1">
        {t('onboarding.appIdTitle')}
      </h2>
      <p class="text-sm text-ink-muted">{t('onboarding.appIdBody')}</p>
      <div class="flex flex-col gap-1.5">
        <label for="onb-appid" class="pf-label">{t('settings.appId')}</label>
        <div class="flex gap-2">
          <input
            id="onb-appid"
            data-autofocus
            class="pf-input font-mono"
            inputmode="numeric"
            autocomplete="off"
            spellcheck="false"
            aria-invalid={appId.trim() !== '' && !appIdValid}
            aria-describedby="onb-appid-hint"
            bind:value={appId}
          />
          <button
            type="button"
            class="pf-btn pf-btn-secondary"
            onclick={() => {
              ui.wizardOpen = true;
            }}>{t('settings.appIdWizard')}</button
          >
        </div>
        <p
          id="onb-appid-hint"
          class="text-xs {appId.trim() !== '' && !appIdValid ? 'text-danger' : 'text-ink-faint'}"
        >
          {appId.trim() !== '' && !appIdValid ? t('settings.appIdInvalid') : t('settings.appIdHint')}
        </p>
      </div>
    {:else}
      <h2 class="text-xl font-semibold tracking-tight outline-none" tabindex="-1">
        {t('onboarding.firstTitle')}
      </h2>
      <p class="text-sm text-ink-muted">{t('onboarding.firstBody')}</p>
      <div class="grid grid-cols-2 gap-2" role="radiogroup" aria-label={t('onboarding.firstTitle')}>
        {#each choices as preset, i (preset.id)}
          <button
            type="button"
            role="radio"
            aria-checked={chosen === preset.id}
            tabindex={chosen === preset.id || (chosen === null && i === 0) ? 0 : -1}
            onkeydown={(e) => {
              radioKey(e, i);
            }}
            class="flex items-center gap-2 rounded-lg border p-3 text-left text-sm transition-colors {chosen ===
            preset.id
              ? 'border-accent bg-accent-soft'
              : 'border-line hover:border-line-strong'}"
            onclick={() => (chosen = preset.id)}
          >
            <span class="flex-1 truncate font-medium">{preset.title}</span>
            {#if chosen === preset.id}<Check size={15} class="text-accent-ink" aria-hidden="true" />{/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>
  <div class="flex items-center gap-2 border-t border-line bg-surface-2/50 px-7 py-3">
    <div class="mr-auto flex gap-1.5" aria-hidden="true">
      {#each [1, 2, 3] as n (n)}
        <span class="h-1.5 w-6 rounded-full {n <= step ? 'bg-accent' : 'bg-surface-3'}"></span>
      {/each}
    </div>
    {#if step > 1}
      <button type="button" class="pf-btn pf-btn-ghost" onclick={() => step--}>{t('actions.back')}</button>
    {/if}
    {#if step === 1}
      <button type="button" class="pf-btn pf-btn-ghost" onclick={() => finish(false)}
        >{t('actions.skip')}</button
      >
    {:else if step === 3}
      <button type="button" class="pf-btn pf-btn-ghost" onclick={() => finish(false)}
        >{t('onboarding.firstSkip')}</button
      >
    {:else if step === 2 && !appIdValid}
      <button type="button" class="pf-btn pf-btn-ghost" onclick={next}>{t('actions.skip')}</button>
    {/if}
    <button
      type="button"
      class="pf-btn pf-btn-primary"
      disabled={(step === 2 && !appIdValid) || (step === 3 && chosen === null)}
      onclick={next}>{step === 3 ? t('actions.finish') : t('actions.continue')}</button
    >
  </div>
</Modal>
