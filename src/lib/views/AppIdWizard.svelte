<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import ExternalLink from '@lucide/svelte/icons/external-link';

  import { api } from '../api';
  import Modal from '../components/Modal.svelte';
  import { t } from '../i18n/index.svelte';
  import { app, attempt } from '../stores/app.svelte';
  import { ui } from '../stores/ui.svelte';
  import { isAppId } from '../status';

  /** Única URL externa que abre el asistente (la valida también el núcleo). */
  const PORTAL = 'https://discord.com/developers/applications';

  let value = $state(app.config?.appId ?? '');
  const valid = $derived(isAppId(value.trim()));
  const steps = $derived([t('wizard.step1'), t('wizard.step2'), t('wizard.step3'), t('wizard.step4')]);

  function close(): void {
    ui.wizardOpen = false;
  }

  async function save(): Promise<void> {
    if (!valid) return;
    if (await app.updateConfig({ appId: value.trim() })) close();
  }
</script>

<Modal label={t('wizard.title')} onclose={close} width="max-w-lg">
  <div class="flex flex-col gap-4 p-6">
    <h2 class="text-lg font-semibold">{t('wizard.title')}</h2>
    <ol class="flex flex-col gap-2.5">
      {#each steps as step, i (i)}
        <li class="flex gap-3 text-sm">
          <span
            class="grid size-6 shrink-0 place-items-center rounded-full bg-accent-soft text-xs font-semibold text-accent-ink"
            >{i + 1}</span
          >
          <span class="pt-0.5">{step}</span>
        </li>
      {/each}
    </ol>
    <button
      type="button"
      class="pf-btn pf-btn-secondary self-start"
      onclick={() => attempt(() => api.openExternal(PORTAL))}
    >
      <ExternalLink size={15} aria-hidden="true" />{t('wizard.openPortal')}
    </button>
    <div class="flex flex-col gap-1.5">
      <label for="wizard-appid" class="pf-label">{t('wizard.paste')}</label>
      <input
        id="wizard-appid"
        data-autofocus
        class="pf-input font-mono"
        inputmode="numeric"
        autocomplete="off"
        spellcheck="false"
        aria-invalid={value.trim() !== '' && !valid}
        aria-describedby="wizard-appid-state"
        bind:value
        onkeydown={(e) => {
          if (e.key === 'Enter') void save();
        }}
      />
      <p
        id="wizard-appid-state"
        class="text-xs {valid ? 'text-success' : 'text-ink-faint'}"
        aria-live="polite"
      >
        {#if valid}<Check size={12} class="inline" aria-hidden="true" />
          {t('wizard.valid')}{:else if value.trim() !== ''}{t('settings.appIdInvalid')}{:else}{t(
            'settings.appIdHint',
          )}{/if}
      </p>
    </div>
  </div>
  <div class="flex justify-end gap-2 border-t border-line bg-surface-2/50 px-6 py-3">
    <button type="button" class="pf-btn pf-btn-ghost" onclick={close}>{t('actions.cancel')}</button>
    <button type="button" class="pf-btn pf-btn-primary" disabled={!valid} onclick={save}
      >{t('actions.save')}</button
    >
  </div>
</Modal>
