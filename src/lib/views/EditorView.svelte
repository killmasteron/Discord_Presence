<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import Pencil from '@lucide/svelte/icons/pencil';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash-2';
  import { onDestroy, onMount, untrack } from 'svelte';

  import { api } from '../api';
  import type { ActivityType } from '../bindings/ActivityType';
  import type { Field } from '../bindings/Field';
  import type { ImageTemplate } from '../bindings/ImageTemplate';
  import type { IssueView } from '../bindings/IssueView';
  import type { Preset } from '../bindings/Preset';
  import type { PreviewView } from '../bindings/PreviewView';
  import type { StatusDisplayType } from '../bindings/StatusDisplayType';
  import type { TimeMode } from '../bindings/TimeMode';
  import { formatClock, parseClock } from '../clock';
  import EmptyState from '../components/EmptyState.svelte';
  import FormField from '../components/FormField.svelte';
  import ActivityCard from '../components/preview/ActivityCard.svelte';
  import Toggle from '../components/Toggle.svelte';
  import { type Key, t } from '../i18n/index.svelte';
  import { thumbnailFor, toPreset } from '../presets';
  import { app, attempt, request } from '../stores/app.svelte';
  import { ui } from '../stores/ui.svelte';
  import { isAppId, templateIssueText } from '../status';

  // Corto: cerrar la ventana la destruye sin esperar a la UI. El núcleo agrupa en el
  // historial las ediciones seguidas del mismo campo y difiere la escritura a disco.
  const SAVE_DELAY = 150;
  const PREVIEW_DELAY = 140;
  const TEXT_MAX = 128;
  // Límites estructurales del núcleo (`preset.rs`): la UI no deja pasarlos.
  const TEMPLATE_TEXT_MAX = 256;
  const TEMPLATE_URL_MAX = 512;
  const TAGS_MAX = 10;
  const TAG_MAX = 24;
  const PARTY_MAX = 2_147_483_647;

  let draft = $state<Preset | null>(null);
  let preview = $state<PreviewView | null>(null);

  /** Discord guarda la URL de una imagen externa con el `?` codificado
   *  (`mp:external/…/https/host/ruta%3Fq%3D…`): quien rehace la URL desde ahí (Lanyard)
   *  pide otra ruta y recibe un 404. */
  const hasQuery = (image: string) => /^https?:\/\/[^?#]*\?/i.test(image.trim());

  /** Imágenes por URL en la vista previa: activas salvo que se desactiven (D-058). */
  const imagesOn = $derived(app.config?.showImages ?? true);

  /** ¿La vista previa tiene alguna imagen por URL que solo se vería cargándola? */
  function hasExternalImage(view: PreviewView): boolean {
    return [view.activity.largeImage, view.activity.smallImage].some(
      (image) => image !== null && /^https:\/\//i.test(image.image) && !thumbnailFor(image.image),
    );
  }
  let saveState = $state<'idle' | 'pending' | 'saved' | 'error'>('idle');
  let previewVariant = $state<'profile' | 'popout'>('profile');
  let previewTheme = $state<'dark' | 'light'>('dark');
  let tagsText = $state('');
  let appIdText = $state('');

  let baseline = '';
  let pendingKey: string | null = null;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  let previewSeq = 0;

  const source = $derived(app.preset(ui.selectedId));

  // Carga el preset seleccionado, y lo recarga si cambia fuera del editor (deshacer,
  // importación, bandeja) mientras no haya cambios sin guardar.
  $effect(() => {
    const current = source ? toPreset($state.snapshot(source)) : null;
    untrack(() => {
      if (!current) {
        if (draft) void flush();
        draft = null;
        baseline = '';
        preview = null;
        return;
      }
      const json = JSON.stringify(current);
      if (draft?.id === current.id && (pendingKey !== null || json === baseline)) return;
      if (draft && draft.id !== current.id) void flush();
      // Lo pendiente era del preset anterior (`flush` ya lo envió).
      pendingKey = null;
      clearTimeout(saveTimer);
      draft = current;
      baseline = json;
      tagsText = current.tags.join(', ');
      appIdText = current.appId ?? '';
      saveState = 'idle';
      schedulePreview(0);
    });
  });

  onMount(() => {
    ui.flushEditor = flush;
    // {time} y {date} cambian solas: refresco periódico de la vista previa.
    const timer = setInterval(() => {
      schedulePreview(0);
    }, 30_000);
    return () => {
      clearInterval(timer);
    };
  });

  onDestroy(() => {
    void flush();
    clearTimeout(previewTimer);
    if (ui.flushEditor === flush) ui.flushEditor = null;
  });

  /**
   * Un campo cambió: guardado diferido. Las ediciones seguidas del mismo campo se agrupan
   * en un único paso de deshacer (`editKey`).
   */
  function changed(key: string): void {
    if (pendingKey !== null && pendingKey !== key) void flush();
    pendingKey = key;
    saveState = 'pending';
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => void flush(), SAVE_DELAY);
    schedulePreview();
  }

  async function flush(): Promise<void> {
    clearTimeout(saveTimer);
    if (!draft) return;
    // Las etiquetas se aplican al salir del campo; un atajo o cambiar de preset no lo hace.
    if (syncTags()) pendingKey ??= 'tags';
    if (pendingKey === null) return;
    const key = pendingKey;
    const previous = baseline;
    pendingKey = null;
    const preset = $state.snapshot(draft);
    // Sin título se guarda todo lo demás con el título anterior; el campo muestra el error.
    if (preset.title.trim() === '') preset.title = savedTitle(previous) ?? t('actions.newPreset');
    baseline = JSON.stringify(preset);
    const ok = await attempt(() => api.presetUpdate(preset, key));
    if (currentId() !== preset.id) return;
    if (ok) {
      saveState = 'saved';
    } else {
      // Sigue pendiente: el siguiente cambio (o «Reintentar») lo vuelve a enviar.
      baseline = previous;
      pendingKey ??= key;
      saveState = 'error';
    }
  }

  function savedTitle(json: string): string | undefined {
    try {
      return (JSON.parse(json) as Preset).title;
    } catch {
      return undefined;
    }
  }

  function schedulePreview(delay = PREVIEW_DELAY): void {
    clearTimeout(previewTimer);
    previewTimer = setTimeout(() => {
      void refreshPreview();
    }, delay);
  }

  /** Preset abierto ahora (puede cambiar mientras se espera al núcleo). */
  function currentId(): string | undefined {
    return draft?.id;
  }

  async function refreshPreview(): Promise<void> {
    if (!draft) return;
    const d = $state.snapshot(draft);
    // Solo vale la respuesta de la última petición (pueden llegar desordenadas).
    const seq = ++previewSeq;
    const result = await request(() => api.preview(d.id, d.title, d.activity));
    if (result && seq === previewSeq && currentId() === d.id) preview = result;
  }

  // --- Problemas por campo ------------------------------------------------------------

  /** Posición de cada botón entre los activos (el validador solo numera esos). */
  const sentIndex = $derived.by(() => {
    let n = 0;
    return (draft?.activity.buttons ?? []).map((b) => (b.enabled ? n++ : -1));
  });

  function issuesFor(...fields: string[]): IssueView[] {
    return preview?.issues.filter((i) => fields.includes(i.field)) ?? [];
  }
  function templateFor(field: string): string[] {
    return (
      preview?.templateIssues.filter((i) => i.field === field).map((i) => templateIssueText(i.issue)) ?? []
    );
  }
  function invalid(...fields: string[]): boolean {
    return issuesFor(...fields).some((i) => i.error);
  }
  function localIssue(field: string, message: string): IssueView {
    return { field, code: field, error: true, min: null, max: null, actual: null, message };
  }

  const errors = $derived(preview?.issues.filter((i) => i.error).length ?? 0);
  const warnings = $derived(
    (preview?.issues.filter((i) => !i.error && i.code !== 'emptyOmitted').length ?? 0) +
      (preview?.templateIssues.length ?? 0),
  );
  const payload = $derived.by(() => {
    if (!preview?.payload) return '';
    try {
      return JSON.stringify(JSON.parse(preview.payload), null, 2);
    } catch {
      return preview.payload;
    }
  });

  // --- Opciones -----------------------------------------------------------------------

  const KINDS: { id: ActivityType; key: Key }[] = [
    { id: 'playing', key: 'editor.kindPlaying' },
    { id: 'listening', key: 'editor.kindListening' },
    { id: 'watching', key: 'editor.kindWatching' },
    { id: 'competing', key: 'editor.kindCompeting' },
  ];
  const DISPLAYS: { id: StatusDisplayType; key: Key }[] = [
    { id: 'name', key: 'editor.statusDisplayName' },
    { id: 'details', key: 'editor.statusDisplayDetails' },
    { id: 'state', key: 'editor.statusDisplayState' },
  ];
  const TIMES: { id: TimeMode['kind']; key: Key }[] = [
    { id: 'none', key: 'editor.timeNone' },
    { id: 'sinceActivation', key: 'editor.timeSinceActivation' },
    { id: 'persistent', key: 'editor.timePersistent' },
    { id: 'sinceDate', key: 'editor.timeSinceDate' },
    { id: 'untilDate', key: 'editor.timeUntilDate' },
    { id: 'fixedDuration', key: 'editor.timeFixedDuration' },
    { id: 'progress', key: 'editor.timeProgress' },
    { id: 'localTime', key: 'editor.timeLocalTime' },
  ];
  const VARIANTS = [
    ['profile', 'editor.previewProfile'],
    ['popout', 'editor.previewPopout'],
  ] as const;
  const THEMES = [
    ['dark', 'editor.previewDark'],
    ['light', 'editor.previewLight'],
  ] as const;

  function setTimeKind(kind: TimeMode['kind']): void {
    if (!draft) return;
    const now = Date.now();
    const mode: TimeMode =
      kind === 'sinceDate'
        ? { kind, atMs: now }
        : kind === 'untilDate'
          ? { kind, atMs: now + 3_600_000 }
          : kind === 'fixedDuration'
            ? { kind, seconds: 3600 }
            : kind === 'progress'
              ? { kind, seconds: 225, positionSecs: 0, repeat: true }
              : { kind };
    draft.activity.time = mode;
    changed('time');
  }

  /** Límites de «Reproduciendo» (los mismos que valida el núcleo). */
  const PROGRESS_MIN = 30;
  const PROGRESS_MAX = 86_400;

  /** Aplica un reloj escrito a la duración o la posición; si no vale, deja el anterior. */
  function setProgress(input: HTMLInputElement, field: 'seconds' | 'positionSecs'): void {
    const time = draft?.activity.time;
    if (time?.kind !== 'progress') return;
    const value = parseClock(input.value);
    if (value !== null) {
      if (field === 'seconds') {
        time.seconds = Math.min(PROGRESS_MAX, Math.max(PROGRESS_MIN, value));
        time.positionSecs = Math.min(time.positionSecs, time.seconds - 1);
      } else {
        time.positionSecs = Math.min(time.seconds - 1, value);
      }
      changed('time');
    }
    input.value = formatClock(time[field]);
  }

  const pad = (n: number) => String(n).padStart(2, '0');
  function toLocalInput(ms: number): string {
    const d = new Date(ms);
    return `${String(d.getFullYear())}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function setDate(value: string): void {
    const ms = new Date(value).getTime();
    if (!draft || Number.isNaN(ms)) return;
    const time = draft.activity.time;
    if (time.kind === 'sinceDate' || time.kind === 'untilDate') {
      time.atMs = ms;
      changed('time');
    }
  }

  /** Pasa el texto de etiquetas al borrador; dice si cambió algo. */
  function syncTags(): boolean {
    if (!draft) return false;
    const tags = [
      ...new Set(
        tagsText
          .split(',')
          .map((s) => s.trim().slice(0, TAG_MAX).trim())
          .filter(Boolean),
      ),
    ].slice(0, TAGS_MAX);
    if (tags.join(',') === draft.tags.join(',')) return false;
    draft.tags = tags;
    return true;
  }

  function commitTags(): void {
    if (syncTags()) changed('tags');
  }

  function setParty(which: 'current' | 'max', value: number): void {
    if (!draft || !Number.isFinite(value)) return;
    draft.activity.party.value[which] = Math.min(PARTY_MAX, Math.max(1, Math.round(value)));
    changed('party');
  }

  function addButton(): void {
    if (!draft || draft.activity.buttons.length >= 2) return;
    draft.activity.buttons.push({ enabled: true, label: '', url: 'https://' });
    changed('buttons');
  }

  function removeButton(index: number): void {
    if (!draft) return;
    draft.activity.buttons.splice(index, 1);
    changed('buttons');
  }

  async function activate(): Promise<void> {
    await flush();
    const id = draft?.id;
    if (id) await attempt(() => api.activate(id));
  }

  const appIdInvalid = $derived(appIdText.trim() !== '' && !isAppId(appIdText.trim()));
  const titleMissing = $derived(draft !== null && draft.title.trim() === '');
</script>

{#snippet sectionTitle(id: string, key: Key)}
  <h2 {id} class="text-xs font-semibold tracking-wider text-ink-faint uppercase">{t(key)}</h2>
{/snippet}

{#snippet sendToggle(field: { enabled: boolean }, label: string, key: string)}
  <Toggle
    checked={field.enabled}
    label="{t('editor.fieldOn')}: {label}"
    hideLabel
    onchange={(on: boolean) => {
      field.enabled = on;
      changed(`${key}.enabled`);
    }}
  />
{/snippet}

{#snippet textField(
  id: string,
  label: Key,
  field: Field<string>,
  issueField: string,
  key: string,
  hint: Key | null,
  url: boolean,
)}
  <FormField
    {id}
    label={t(label)}
    hint={hint ? t(hint) : undefined}
    issues={issuesFor(issueField)}
    extra={templateFor(issueField)}
  >
    {#snippet aside()}
      <span class="flex items-center gap-2">
        {#if !url && field.enabled}
          <span
            class="text-xs tabular-nums {field.value.length > TEXT_MAX ? 'text-danger' : 'text-ink-faint'}"
            >{field.value.length}/{TEXT_MAX}</span
          >
        {/if}
        {@render sendToggle(field, t(label), key)}
      </span>
    {/snippet}
    <input
      {id}
      class="pf-input"
      type={url ? 'url' : 'text'}
      spellcheck={!url}
      disabled={!field.enabled}
      aria-invalid={invalid(issueField)}
      aria-describedby="{hint ? `${id}-hint ` : ''}{id}-issues"
      placeholder={url ? 'https://' : ''}
      maxlength={url ? TEMPLATE_URL_MAX : TEMPLATE_TEXT_MAX}
      bind:value={field.value}
      oninput={() => {
        changed(key);
      }}
    />
  </FormField>
{/snippet}

{#snippet imageFields(prefix: 'large' | 'small', image: Field<ImageTemplate>)}
  {@const label = t(prefix === 'large' ? 'editor.largeImage' : 'editor.smallImage')}
  <div class="flex flex-col gap-3 rounded-lg border border-line p-3">
    <div class="flex items-center justify-between">
      <span class="pf-label">{label}</span>
      {@render sendToggle(image, label, prefix)}
    </div>
    {#if image.enabled}
      <FormField
        id="{prefix}-image"
        label={t('editor.image')}
        issues={issuesFor(`assets.${prefix}_image`)}
        extra={hasQuery(image.value.image) ? [t('editor.imageQuery')] : []}
      >
        <input
          id="{prefix}-image"
          class="pf-input"
          spellcheck="false"
          aria-invalid={invalid(`assets.${prefix}_image`)}
          aria-describedby="{prefix}-image-issues"
          maxlength={TEMPLATE_URL_MAX}
          bind:value={image.value.image}
          oninput={() => {
            changed(`${prefix}.image`);
          }}
        />
      </FormField>
      {@render textField(
        `${prefix}-text`,
        'editor.imageText',
        image.value.text,
        `assets.${prefix}_text`,
        `${prefix}.text`,
        null,
        false,
      )}
      {@render textField(
        `${prefix}-url`,
        'editor.imageUrl',
        image.value.url,
        `assets.${prefix}_url`,
        `${prefix}.url`,
        null,
        true,
      )}
    {/if}
  </div>
{/snippet}

{#if !draft}
  <EmptyState title={t('editor.emptyTitle')} body={t('editor.emptyBody')}>
    {#snippet icon()}<Pencil size={22} />{/snippet}
    <button
      type="button"
      class="pf-btn pf-btn-primary"
      onclick={() => {
        ui.open('library');
      }}>{t('nav.library')}</button
    >
  </EmptyState>
{:else}
  {@const a = draft.activity}
  {@const isActive = app.activeId === draft.id}
  <div class="grid h-full grid-cols-[minmax(0,1fr)_340px]">
    <div class="overflow-y-auto px-8 pt-7 pb-10">
      <header class="mb-6 flex items-center gap-3">
        <h1 class="mr-auto truncate text-2xl font-semibold tracking-tight">
          {draft.title || t('editor.title')}
        </h1>
        {#if saveState === 'error'}
          <span class="flex items-center gap-2 text-xs text-danger" role="alert">
            {t('editor.saveFailed')}
            <button type="button" class="pf-btn pf-btn-secondary min-h-7 px-2" onclick={() => void flush()}>
              {t('actions.retry')}
            </button>
          </span>
        {:else}
          <span class="text-xs text-ink-faint">
            {saveState === 'pending' ? t('editor.saving') : saveState === 'saved' ? t('editor.saved') : ''}
          </span>
        {/if}
        <button type="button" class="pf-btn pf-btn-primary" disabled={isActive} onclick={activate}>
          {isActive ? t('actions.active') : t('actions.activate')}
        </button>
      </header>

      <div class="flex max-w-2xl flex-col gap-8">
        <section class="flex flex-col gap-4" aria-labelledby="sec-preset">
          {@render sectionTitle('sec-preset', 'editor.sectionPreset')}
          <FormField
            id="title"
            label={t('editor.presetTitle')}
            issues={titleMissing ? [localIssue('title', t('editor.titleRequired'))] : []}
          >
            <input
              id="title"
              class="pf-input"
              maxlength="64"
              aria-invalid={titleMissing}
              aria-describedby="title-issues"
              bind:value={draft.title}
              oninput={() => {
                changed('title');
              }}
            />
          </FormField>
          <div class="grid grid-cols-2 gap-4">
            <FormField id="tags" label={t('editor.tags')} hint={t('editor.tagsHint')}>
              <input
                id="tags"
                class="pf-input"
                aria-describedby="tags-hint"
                maxlength={TAGS_MAX * (TAG_MAX + 2)}
                bind:value={tagsText}
                onblur={commitTags}
              />
            </FormField>
            <FormField
              id="preset-appid"
              label={t('editor.appId')}
              hint={t('editor.appIdHint')}
              issues={appIdInvalid ? [localIssue('appId', t('settings.appIdInvalid'))] : []}
            >
              <input
                id="preset-appid"
                class="pf-input font-mono"
                inputmode="numeric"
                spellcheck="false"
                aria-invalid={appIdInvalid}
                aria-describedby="preset-appid-hint preset-appid-issues"
                maxlength="20"
                bind:value={appIdText}
                oninput={() => {
                  // Solo llega al borrador un ID válido (o vacío): el núcleo rechaza el resto.
                  if (!draft) return;
                  const value = appIdText.trim();
                  if (value !== '' && !isAppId(value)) return;
                  draft.appId = value === '' ? null : value;
                  changed('appId');
                }}
              />
            </FormField>
          </div>
        </section>

        <section class="flex flex-col gap-4" aria-labelledby="sec-activity">
          {@render sectionTitle('sec-activity', 'editor.sectionActivity')}
          <fieldset class="flex flex-col">
            <legend class="pf-label mb-1.5">{t('editor.kind')}</legend>
            <div class="flex flex-wrap gap-1.5">
              {#each KINDS as kind (kind.id)}
                <label
                  class="cursor-pointer rounded-md border px-3 py-1.5 text-sm transition-colors has-focus-visible:ring-2 has-focus-visible:ring-(--accent-ring)
                    {a.kind === kind.id
                    ? 'border-accent bg-accent-soft text-ink'
                    : 'border-line text-ink-muted hover:border-line-strong'}"
                >
                  <input
                    type="radio"
                    name="kind"
                    class="sr-only"
                    value={kind.id}
                    checked={a.kind === kind.id}
                    onchange={() => {
                      a.kind = kind.id;
                      changed('kind');
                    }}
                  />
                  {t(kind.key)}
                </label>
              {/each}
            </div>
          </fieldset>
          {@render textField('name', 'editor.name', a.name, 'name', 'name', 'editor.nameHint', false)}
          <FormField
            id="status-display"
            label={t('editor.statusDisplay')}
            issues={issuesFor('status_display_type')}
          >
            {#snippet aside()}
              {@render sendToggle(a.statusDisplay, t('editor.statusDisplay'), 'statusDisplay')}
            {/snippet}
            <select
              id="status-display"
              class="pf-input"
              disabled={!a.statusDisplay.enabled}
              bind:value={a.statusDisplay.value}
              onchange={() => {
                changed('statusDisplay');
              }}
            >
              {#each DISPLAYS as d (d.id)}<option value={d.id}>{t(d.key)}</option>{/each}
            </select>
          </FormField>
        </section>

        <section class="flex flex-col gap-4" aria-labelledby="sec-text">
          {@render sectionTitle('sec-text', 'editor.sectionText')}
          <p class="pf-hint -mt-2">{t('editor.variablesHelp')}</p>
          {@render textField('details', 'editor.details', a.details, 'details', 'details', null, false)}
          {@render textField(
            'details-url',
            'editor.detailsUrl',
            a.detailsUrl,
            'details_url',
            'detailsUrl',
            null,
            true,
          )}
          {@render textField('state', 'editor.state', a.state, 'state', 'state', null, false)}
          {@render textField('state-url', 'editor.stateUrl', a.stateUrl, 'state_url', 'stateUrl', null, true)}
        </section>

        <section class="flex flex-col gap-3" aria-labelledby="sec-images">
          {@render sectionTitle('sec-images', 'editor.sectionImages')}
          {@render imageFields('large', a.largeImage)}
          {@render imageFields('small', a.smallImage)}
        </section>

        <section class="flex flex-col gap-4" aria-labelledby="sec-time">
          {@render sectionTitle('sec-time', 'editor.sectionTime')}
          <FormField
            id="time-kind"
            label={t('editor.time')}
            issues={issuesFor('timestamps.start', 'timestamps.end')}
          >
            <select
              id="time-kind"
              class="pf-input"
              aria-describedby="time-kind-issues"
              value={a.time.kind}
              onchange={(e) => {
                setTimeKind(e.currentTarget.value as TimeMode['kind']);
              }}
            >
              {#each TIMES as mode (mode.id)}<option value={mode.id}>{t(mode.key)}</option>{/each}
            </select>
          </FormField>
          {#if a.time.kind === 'sinceDate' || a.time.kind === 'untilDate'}
            <FormField id="time-date" label={t('editor.date')}>
              <input
                id="time-date"
                type="datetime-local"
                class="pf-input w-64"
                value={toLocalInput(a.time.atMs)}
                onchange={(e) => {
                  setDate(e.currentTarget.value);
                }}
              />
            </FormField>
          {:else if a.time.kind === 'fixedDuration'}
            {@const time = a.time}
            <FormField id="time-duration" label={t('editor.duration')}>
              <input
                id="time-duration"
                type="number"
                min="1"
                max="1440"
                class="pf-input w-40"
                value={Math.round(time.seconds / 60)}
                onchange={(e) => {
                  const minutes = Math.min(1440, Math.max(1, Math.round(e.currentTarget.valueAsNumber || 1)));
                  time.seconds = minutes * 60;
                  changed('time');
                }}
              />
            </FormField>
          {:else if a.time.kind === 'progress'}
            {@const time = a.time}
            <div class="grid grid-cols-2 gap-4">
              <FormField
                id="progress-duration"
                label={t('editor.progressDuration')}
                hint={t('editor.progressClockHint')}
              >
                <input
                  id="progress-duration"
                  type="text"
                  inputmode="numeric"
                  maxlength="8"
                  placeholder="3:45"
                  class="pf-input"
                  aria-describedby="progress-duration-hint"
                  value={formatClock(time.seconds)}
                  onchange={(e) => {
                    setProgress(e.currentTarget, 'seconds');
                  }}
                />
              </FormField>
              <FormField
                id="progress-position"
                label={t('editor.progressPosition')}
                hint={t('editor.progressPositionHint')}
              >
                <input
                  id="progress-position"
                  type="text"
                  inputmode="numeric"
                  maxlength="8"
                  placeholder="0:00"
                  class="pf-input"
                  aria-describedby="progress-position-hint"
                  value={formatClock(time.positionSecs)}
                  onchange={(e) => {
                    setProgress(e.currentTarget, 'positionSecs');
                  }}
                />
              </FormField>
            </div>
            <div class="flex flex-col gap-1">
              <Toggle
                checked={time.repeat}
                label={t('editor.progressRepeat')}
                onchange={(on: boolean) => {
                  time.repeat = on;
                  changed('time');
                }}
              />
              <p class="pf-hint">{t('editor.progressRepeatHint')}</p>
            </div>
            {#if a.kind !== 'listening' && a.kind !== 'watching'}
              <div
                class="flex flex-wrap items-center gap-3 rounded-md bg-warning-soft px-3 py-2 text-sm text-ink"
              >
                <p class="min-w-0 flex-1">{t('editor.progressKindHint')}</p>
                <button
                  type="button"
                  class="pf-btn pf-btn-secondary"
                  onclick={() => {
                    a.kind = 'listening';
                    changed('kind');
                  }}>{t('editor.progressUseListening')}</button
                >
              </div>
            {/if}
          {/if}
        </section>

        <section class="flex flex-col gap-4" aria-labelledby="sec-party">
          <div class="flex items-center justify-between">
            {@render sectionTitle('sec-party', 'editor.sectionParty')}
            <Toggle
              checked={a.party.enabled}
              label={t('editor.party')}
              onchange={(on: boolean) => {
                a.party.enabled = on;
                changed('party.enabled');
              }}
            />
          </div>
          {#if a.party.enabled}
            <div class="grid grid-cols-2 gap-4">
              <FormField id="party-current" label={t('editor.partyCurrent')} issues={issuesFor('party.size')}>
                <input
                  id="party-current"
                  type="number"
                  min="1"
                  class="pf-input"
                  aria-invalid={invalid('party.size')}
                  aria-describedby="party-current-issues"
                  max={PARTY_MAX}
                  value={a.party.value.current}
                  oninput={(e) => {
                    setParty('current', e.currentTarget.valueAsNumber);
                  }}
                />
              </FormField>
              <FormField id="party-max" label={t('editor.partyMax')}>
                <input
                  id="party-max"
                  type="number"
                  min="1"
                  class="pf-input"
                  aria-invalid={invalid('party.size')}
                  max={PARTY_MAX}
                  value={a.party.value.max}
                  oninput={(e) => {
                    setParty('max', e.currentTarget.valueAsNumber);
                  }}
                />
              </FormField>
            </div>
          {/if}
        </section>

        <section class="flex flex-col gap-3" aria-labelledby="sec-buttons">
          {@render sectionTitle('sec-buttons', 'editor.sectionButtons')}
          <p class="pf-hint -mt-1">{t('editor.buttonsNote')}</p>
          {#each a.buttons as button, i (i)}
            {@const n = sentIndex[i] ?? -1}
            {@const name = t('editor.buttonLabel', { n: i + 1 })}
            {@const labelField = `buttons[${String(n)}].label`}
            {@const urlField = `buttons[${String(n)}].url`}
            <div class="flex flex-col gap-3 rounded-lg border border-line p-3">
              <div class="flex items-center gap-2">
                {@render sendToggle(button, name, `buttons.${String(i)}`)}
                <span class="pf-label mr-auto">{name}</span>
                <button
                  type="button"
                  class="pf-icon-btn hover:text-danger"
                  aria-label="{t('actions.remove')}: {name}"
                  title={t('actions.remove')}
                  onclick={() => {
                    removeButton(i);
                  }}><Trash size={15} /></button
                >
              </div>
              <FormField
                id="button-{i}-label"
                label={name}
                issues={n >= 0 ? issuesFor(labelField, `buttons[${String(n)}]`) : []}
                extra={templateFor(`buttons[${String(i)}].label`)}
              >
                <input
                  id="button-{i}-label"
                  class="pf-input"
                  disabled={!button.enabled}
                  aria-invalid={n >= 0 && invalid(labelField)}
                  aria-describedby="button-{i}-label-issues"
                  maxlength={TEMPLATE_TEXT_MAX}
                  bind:value={button.label}
                  oninput={() => {
                    changed(`buttons.${String(i)}.label`);
                  }}
                />
              </FormField>
              <FormField
                id="button-{i}-url"
                label={t('editor.buttonUrl', { n: i + 1 })}
                issues={n >= 0 ? issuesFor(urlField) : []}
              >
                <input
                  id="button-{i}-url"
                  class="pf-input"
                  type="url"
                  spellcheck="false"
                  disabled={!button.enabled}
                  aria-invalid={n >= 0 && invalid(urlField)}
                  aria-describedby="button-{i}-url-issues"
                  maxlength={TEMPLATE_URL_MAX}
                  bind:value={button.url}
                  oninput={() => {
                    changed(`buttons.${String(i)}.url`);
                  }}
                />
              </FormField>
            </div>
          {/each}
          {#if a.buttons.length < 2}
            <button type="button" class="pf-btn pf-btn-secondary self-start" onclick={addButton}>
              <Plus size={15} aria-hidden="true" />{t('editor.addButton')}
            </button>
          {:else}
            <p class="pf-hint">{t('editor.maxButtons')}</p>
          {/if}
        </section>
      </div>
    </div>

    <aside
      class="flex flex-col gap-4 overflow-y-auto border-l border-line bg-surface-1/50 p-5"
      aria-label={t('editor.preview')}
    >
      <h2 class="text-sm font-semibold">{t('editor.preview')}</h2>
      <div class="flex gap-2">
        <div
          class="flex flex-1 rounded-md border border-line bg-surface-1 p-0.5"
          role="group"
          aria-label={t('editor.preview')}
        >
          {#each VARIANTS as [id, key] (id)}
            <button
              type="button"
              aria-pressed={previewVariant === id}
              class="flex-1 rounded-[5px] px-2 py-1 text-xs {previewVariant === id
                ? 'bg-surface-3 font-medium'
                : 'text-ink-muted'}"
              onclick={() => (previewVariant = id)}>{t(key)}</button
            >
          {/each}
        </div>
        <div
          class="flex rounded-md border border-line bg-surface-1 p-0.5"
          role="group"
          aria-label={t('settings.theme')}
        >
          {#each THEMES as [id, key] (id)}
            <button
              type="button"
              aria-pressed={previewTheme === id}
              class="rounded-[5px] px-2 py-1 text-xs {previewTheme === id
                ? 'bg-surface-3 font-medium'
                : 'text-ink-muted'}"
              onclick={() => (previewTheme = id)}>{t(key)}</button
            >
          {/each}
        </div>
      </div>

      <!-- Solo se anuncia cuando cambia la validez, no en cada pulsación. -->
      <span class="sr-only" aria-live="polite"
        >{preview ? (preview.valid ? t('editor.valid') : t('editor.validityInvalid')) : ''}</span
      >
      {#if preview}
        <ActivityCard
          activity={preview.activity}
          variant={previewVariant}
          theme={previewTheme}
          user={app.status?.user ?? null}
          loadImages={imagesOn}
        />
        {#if !imagesOn && hasExternalImage(preview)}
          <p class="flex items-center justify-between gap-2 text-xs text-ink-muted">
            <span>{t('editor.previewImagesOff')}</span>
            <button
              type="button"
              class="shrink-0 font-medium text-accent-ink hover:underline"
              onclick={() => void app.updateConfig({ showImages: true })}
              >{t('editor.previewImagesOn')}</button
            >
          </p>
        {/if}
        <div
          class="flex items-start gap-2 rounded-md p-2.5 text-sm {preview.valid
            ? 'bg-success-soft'
            : 'bg-danger-soft'}"
        >
          {#if preview.valid}
            <Check size={16} class="mt-0.5 shrink-0 text-success" aria-hidden="true" />
            <span
              >{t('editor.valid')}{warnings > 0
                ? ` · ${t('editor.warnings', { count: warnings })}`
                : ''}</span
            >
          {:else}
            <CircleAlert size={16} class="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
            <span>{t('editor.invalid', { count: errors })}</span>
          {/if}
        </div>
        {#if payload}
          <details class="text-xs">
            <summary class="cursor-pointer text-ink-muted">{t('editor.payload')}</summary>
            <pre
              class="mt-2 overflow-x-auto rounded-md bg-surface-2 p-3 font-mono text-[11px] leading-relaxed select-text">{payload}</pre>
          </details>
        {/if}
      {:else}
        <div class="pf-skeleton h-32"></div>
      {/if}
    </aside>
  </div>
{/if}
