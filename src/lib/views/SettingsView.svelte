<script lang="ts">
  import FolderOpen from '@lucide/svelte/icons/folder-open';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import type { Snippet } from 'svelte';

  import { api, errorMessage } from '../api';
  import type { Locale } from '../bindings/Locale';
  import type { Shortcuts } from '../bindings/Shortcuts';
  import type { Theme } from '../bindings/Theme';
  import FormField from '../components/FormField.svelte';
  import Toggle from '../components/Toggle.svelte';
  import { t } from '../i18n/index.svelte';
  import { app, request } from '../stores/app.svelte';
  import { toasts } from '../stores/toasts.svelte';
  import { isHexColor, ui } from '../stores/ui.svelte';
  import { isAppId } from '../status';

  const ACCENTS = [
    ['#7c6cff', 'violet'],
    ['#5865f2', 'blurple'],
    ['#3ba55d', 'green'],
    ['#f0b232', 'yellow'],
    ['#eb459e', 'pink'],
    ['#ed4245', 'red'],
    ['#00a8fc', 'blue'],
  ] as const;

  const config = $derived(app.config);
  const autostart = $derived(app.info?.autostart ?? null);

  // Sigue al valor guardado (onboarding, asistente) salvo mientras se está escribiendo:
  // una instantánea (rotación, atajo global…) no pisa lo que aún no se ha confirmado.
  let appIdText = $state(app.config?.appId ?? '');
  let appIdEditing = $state(false);
  $effect(() => {
    const saved = app.config?.appId ?? '';
    if (!appIdEditing) appIdText = saved;
  });
  const appIdError = $derived(appIdText.trim() !== '' && !isAppId(appIdText.trim()));
  let shortcutErrors = $state<Record<keyof Shortcuts, string | null>>({ toggle: null, next: null });

  function saveAppId(): void {
    const value = appIdText.trim();
    if (value !== '' && !isAppId(value)) return;
    if ((config?.appId ?? '') === value) return;
    void app.updateConfig({ appId: value === '' ? null : value });
  }

  async function saveShortcut(which: keyof Shortcuts, raw: string): Promise<void> {
    if (!config) return;
    const text = raw.trim();
    if (text !== '') {
      try {
        await api.shortcutCheck(text);
      } catch (error) {
        shortcutErrors[which] = `${t('settings.shortcutInvalid')}: ${errorMessage(error)}`;
        return;
      }
    }
    shortcutErrors[which] = null;
    await app.updateConfig({ shortcuts: { ...config.shortcuts, [which]: text === '' ? null : text } });
  }

  async function setAutostart(enabled: boolean): Promise<void> {
    const result = await request(() => api.autostartSet(enabled));
    if (result && app.info) app.info.autostart = result;
  }

  async function resetBuiltins(): Promise<void> {
    const count = await request(() => api.presetsResetBuiltin());
    if (count !== undefined) toasts.push('success', t('settings.resetBuiltinsDone', { count }));
  }
</script>

{#snippet row(title: string, hint: string | null, control: Snippet)}
  <div class="flex items-center gap-4 py-3">
    <div class="mr-auto">
      <p class="text-sm font-medium">{title}</p>
      {#if hint}<p class="pf-hint">{hint}</p>{/if}
    </div>
    {@render control()}
  </div>
{/snippet}

{#if config}
  <div class="h-full overflow-y-auto px-8 pt-7 pb-10">
    <header class="mb-6">
      <h1 class="text-2xl font-semibold tracking-tight">{t('settings.title')}</h1>
    </header>

    <div class="flex max-w-2xl flex-col gap-5">
      <section class="pf-card flex flex-col gap-4 p-5" aria-labelledby="set-discord">
        <h2 id="set-discord" class="font-semibold">{t('settings.discord')}</h2>
        <FormField id="app-id" label={t('settings.appId')} hint={t('settings.appIdHint')}>
          <div class="flex gap-2">
            <input
              id="app-id"
              class="pf-input font-mono"
              inputmode="numeric"
              spellcheck="false"
              autocomplete="off"
              placeholder="123456789012345678"
              aria-invalid={appIdError}
              aria-describedby={appIdError ? 'app-id-hint app-id-error' : 'app-id-hint'}
              value={appIdText}
              oninput={(e) => {
                appIdEditing = true;
                appIdText = e.currentTarget.value;
              }}
              onchange={() => {
                saveAppId();
                // Un ID con erratas se queda a la vista para corregirlo.
                appIdEditing = appIdError;
              }}
              onblur={() => {
                appIdEditing = appIdError;
              }}
              onkeydown={(e) => {
                if (e.key === 'Enter') saveAppId();
              }}
            />
            <button
              type="button"
              class="pf-btn pf-btn-secondary"
              onclick={() => {
                ui.wizardOpen = true;
              }}
            >
              <Sparkles size={15} aria-hidden="true" />{t('settings.appIdWizard')}
            </button>
          </div>
        </FormField>
        {#if appIdError}<p id="app-id-error" class="-mt-2 text-xs text-danger">
            {t('settings.appIdInvalid')}
          </p>{/if}
        {@render row(t('settings.showAvatar'), t('settings.showAvatarHint'), showAvatar)}
        {#snippet showAvatar()}
          <Toggle
            checked={config.showAvatar}
            label={t('settings.showAvatar')}
            hideLabel
            onchange={(on: boolean) => void app.updateConfig({ showAvatar: on })}
          />
        {/snippet}
        {@render row(t('settings.showImages'), t('settings.showImagesHint'), showImages)}
        {#snippet showImages()}
          <Toggle
            checked={config.showImages ?? true}
            label={t('settings.showImages')}
            hideLabel
            onchange={(on: boolean) => void app.updateConfig({ showImages: on })}
          />
        {/snippet}
      </section>

      <section class="pf-card flex flex-col gap-4 p-5" aria-labelledby="set-appearance">
        <h2 id="set-appearance" class="font-semibold">{t('settings.appearance')}</h2>
        <div class="grid grid-cols-2 gap-4">
          <div class="flex flex-col gap-1.5">
            <label for="locale" class="pf-label">{t('settings.language')}</label>
            <select
              id="locale"
              class="pf-input"
              value={config.locale}
              onchange={(e) => void app.updateConfig({ locale: e.currentTarget.value as Locale })}
            >
              <option value="system">{t('settings.languageSystem')}</option>
              <option value="es">Español</option>
              <option value="en">English</option>
            </select>
          </div>
          <div class="flex flex-col gap-1.5">
            <label for="theme" class="pf-label">{t('settings.theme')}</label>
            <select
              id="theme"
              class="pf-input"
              value={config.theme}
              onchange={(e) => void app.updateConfig({ theme: e.currentTarget.value as Theme })}
            >
              <option value="dark">{t('settings.themeDark')}</option>
              <option value="light">{t('settings.themeLight')}</option>
              <option value="system">{t('settings.themeSystem')}</option>
            </select>
          </div>
        </div>
        <fieldset>
          <legend class="pf-label mb-2">{t('settings.accent')}</legend>
          <div class="flex flex-wrap items-center gap-2">
            {#each ACCENTS as [color, name] (color)}
              <label
                class="relative grid size-8 cursor-pointer place-items-center rounded-full ring-offset-2 ring-offset-surface-1 has-checked:ring-2 has-checked:ring-ink has-focus-visible:ring-2 has-focus-visible:ring-(--accent-ring)"
                title={t(`settings.accentNames.${name}`)}
              >
                <input
                  type="radio"
                  name="accent"
                  class="sr-only"
                  value={color}
                  aria-label={t(`settings.accentNames.${name}`)}
                  checked={config.accent.toLowerCase() === color}
                  onchange={() => void app.updateConfig({ accent: color })}
                />
                <svg viewBox="0 0 32 32" class="size-8" aria-hidden="true"
                  ><circle cx="16" cy="16" r="16" fill={color} /></svg
                >
              </label>
            {/each}
            <label class="ml-2 flex items-center gap-2 text-sm text-ink-muted">
              <input
                type="color"
                class="h-8 w-10 cursor-pointer rounded border border-line bg-transparent"
                value={config.accent}
                onchange={(e) => {
                  const color = e.currentTarget.value;
                  if (isHexColor(color)) void app.updateConfig({ accent: color });
                }}
              />
              {config.accent}
            </label>
          </div>
        </fieldset>
      </section>

      <section class="pf-card flex flex-col divide-y divide-line px-5 py-2" aria-labelledby="set-behavior">
        <h2 id="set-behavior" class="py-3 font-semibold">{t('settings.behavior')}</h2>
        {#snippet closeToTray()}
          <Toggle
            checked={config.closeToTray}
            label={t('settings.closeToTray')}
            hideLabel
            onchange={(on: boolean) => void app.updateConfig({ closeToTray: on })}
          />
        {/snippet}
        {@render row(t('settings.closeToTray'), t('settings.closeToTrayHint'), closeToTray)}
        {#snippet autostartControl()}
          {#if autostart && autostart.enabled && !autostart.pathMatches}
            <button type="button" class="pf-btn pf-btn-secondary" onclick={() => setAutostart(true)}>
              {t('settings.autostartFix')}
            </button>
          {/if}
          <Toggle
            checked={autostart?.enabled ?? false}
            disabled={autostart?.disabledByUser ?? false}
            label={t('settings.autostart')}
            hideLabel
            onchange={(on: boolean) => setAutostart(on)}
          />
        {/snippet}
        {@render row(
          t('settings.autostart'),
          autostart?.disabledByUser
            ? t('settings.autostartDisabledByUser')
            : autostart?.enabled && !autostart.pathMatches
              ? t('settings.autostartMoved')
              : null,
          autostartControl,
        )}
      </section>

      <section class="pf-card flex flex-col gap-4 p-5" aria-labelledby="set-shortcuts">
        <div>
          <h2 id="set-shortcuts" class="font-semibold">{t('settings.shortcuts')}</h2>
          <p class="pf-hint">{t('settings.shortcutHint')}</p>
        </div>
        <div class="grid grid-cols-2 gap-4">
          {#each [['toggle', 'settings.shortcutToggle'], ['next', 'settings.shortcutNext']] as const as [which, label] (which)}
            <div class="flex flex-col gap-1.5">
              <label for="shortcut-{which}" class="pf-label">{t(label)}</label>
              <input
                id="shortcut-{which}"
                class="pf-input font-mono"
                spellcheck="false"
                autocomplete="off"
                placeholder="Ctrl+Alt+P"
                aria-invalid={shortcutErrors[which] !== null}
                aria-describedby={shortcutErrors[which] ? `shortcut-${which}-error` : undefined}
                value={config.shortcuts[which] ?? ''}
                onchange={(e) => saveShortcut(which, e.currentTarget.value)}
              />
              {#if shortcutErrors[which]}
                <p id="shortcut-{which}-error" class="text-xs text-danger">{shortcutErrors[which]}</p>
              {/if}
            </div>
          {/each}
        </div>
      </section>

      <section class="pf-card flex flex-col gap-3 p-5" aria-labelledby="set-data">
        <h2 id="set-data" class="font-semibold">{t('settings.data')}</h2>
        <div class="flex items-center gap-3">
          <div class="mr-auto min-w-0">
            <p class="text-sm font-medium">
              {t('settings.dataDir')}
              {#if app.snapshot?.portable}<span class="ml-1 rounded-full bg-accent-soft px-2 py-0.5 text-xs"
                  >{t('settings.portable')}</span
                >{/if}
            </p>
            <p class="truncate font-mono text-xs text-ink-faint select-text" title={app.snapshot?.dataDir}>
              {app.snapshot?.dataDir}
            </p>
          </div>
          <button type="button" class="pf-btn pf-btn-secondary" onclick={() => request(api.openDataDir)}>
            <FolderOpen size={15} aria-hidden="true" />{t('settings.openDataDir')}
          </button>
        </div>
        <div class="flex items-center gap-3 border-t border-line pt-3">
          <div class="mr-auto">
            <p class="text-sm font-medium">{t('settings.resetBuiltins')}</p>
            <p class="pf-hint">{t('settings.resetBuiltinsHint')}</p>
          </div>
          <button type="button" class="pf-btn pf-btn-secondary" onclick={resetBuiltins}>
            <RotateCcw size={15} aria-hidden="true" />{t('actions.reset')}
          </button>
        </div>
      </section>

      <p class="text-center text-xs text-ink-faint">
        {t('app.name')} · {t('settings.version', { version: app.snapshot?.version ?? '' })}
      </p>
    </div>
  </div>
{/if}
