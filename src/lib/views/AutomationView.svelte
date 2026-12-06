<script lang="ts">
  import Calendar from '@lucide/svelte/icons/calendar';
  import Cpu from '@lucide/svelte/icons/cpu';
  import Plus from '@lucide/svelte/icons/plus';
  import Repeat from '@lucide/svelte/icons/repeat';
  import Trash from '@lucide/svelte/icons/trash-2';

  import { api } from '../api';
  import type { Config } from '../bindings/Config';
  import type { Mode } from '../bindings/Mode';
  import type { ProcessRule } from '../bindings/ProcessRule';
  import type { ScheduleRule } from '../bindings/ScheduleRule';
  import Toggle from '../components/Toggle.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { app, attempt } from '../stores/app.svelte';
  import { toasts } from '../stores/toasts.svelte';

  const config = $derived(app.config);
  const presets = $derived(app.presets);
  const mode = $derived(app.snapshot?.state.mode ?? 'manual');

  let newExe = $state('');
  let newExePreset = $state('');

  const ruleId = (prefix: string) =>
    `${prefix}_${Date.now().toString(36)}${Math.floor(Math.random() * 1e6).toString(36)}`;

  function update(patch: Partial<Config>): void {
    void app.updateConfig(patch);
  }

  async function setMode(next: Mode): Promise<void> {
    if (next === mode) return;
    if (await attempt(() => api.setMode(next))) return;
    // Falló: el radio vuelve al modo real.
    const current = document.querySelector<HTMLInputElement>(`input[name="mode"][value="${mode}"]`);
    if (current) current.checked = true;
  }

  /** Quita una regla y ofrece deshacer (la configuración no entra en el historial). */
  function removeRule(key: 'schedules' | 'processRules', id: string): void {
    if (!config) return;
    const restore: Partial<Config> =
      key === 'schedules'
        ? { schedules: $state.snapshot(config.schedules) }
        : { processRules: $state.snapshot(config.processRules) };
    update(
      key === 'schedules'
        ? { schedules: config.schedules.filter((r) => r.id !== id) }
        : { processRules: config.processRules.filter((r) => r.id !== id) },
    );
    toasts.push('info', t('automation.ruleRemoved'), {
      label: t('actions.undo'),
      run: () => {
        update(restore);
      },
    });
  }

  // --- Rotación ---------------------------------------------------------------------

  function toggleRotationPreset(id: string, on: boolean): void {
    if (!config) return;
    const list = config.rotation.presets.filter((p) => p !== id);
    const presets = on ? [...list, id] : list;
    const enabled = config.rotation.enabled;
    void app.updateConfig({ rotation: { ...config.rotation, presets } }).then(async (ok) => {
      // Rotación activada esperando presets: con el primero empieza (en manual no rota).
      if (ok && enabled && on && mode === 'manual') await attempt(() => api.setMode('automatic'));
    });
  }

  /** Encendida si rota de verdad, o si espera a que se elijan presets. */
  const rotationOn = $derived(
    app.rotating ||
      (config?.rotation.enabled === true && !config.rotation.presets.some((id) => app.preset(id))),
  );

  async function toggleRotation(on: boolean): Promise<void> {
    if ((await app.setRotation(on)) === 'empty') toasts.push('info', t('status.rotationEmpty'));
  }

  // --- Horarios ---------------------------------------------------------------------

  const toTime = (minute: number) =>
    `${String(Math.floor(minute / 60)).padStart(2, '0')}:${String(minute % 60).padStart(2, '0')}`;
  /** `null` si el campo está vacío o incompleto: no se toma como 00:00. */
  const fromTime = (value: string): number | null => {
    const match = /^(\d{1,2}):(\d{2})/.exec(value);
    if (!match) return null;
    return Math.min(1439, Number(match[1]) * 60 + Number(match[2]));
  };

  function setTime(index: number, which: 'startMinute' | 'endMinute', input: HTMLInputElement): void {
    const rule = config?.schedules[index];
    const minute = fromTime(input.value);
    if (!rule) return;
    if (minute === null) {
      input.value = toTime(rule[which]);
      return;
    }
    setSchedule(index, { [which]: minute });
  }

  function setSchedule(index: number, patch: Partial<ScheduleRule>): void {
    if (!config) return;
    update({ schedules: config.schedules.map((r, i) => (i === index ? { ...r, ...patch } : r)) });
  }

  function addSchedule(): void {
    const first = presets[0];
    if (!config || !first) return;
    const rule: ScheduleRule = {
      id: ruleId('s'),
      enabled: true,
      preset: first.id,
      days: [1, 2, 3, 4, 5],
      startMinute: 9 * 60,
      endMinute: 17 * 60,
    };
    update({ schedules: [...config.schedules, rule] });
  }

  function toggleDay(index: number, rule: ScheduleRule, day: number): void {
    const days = rule.days.includes(day) ? rule.days.filter((d) => d !== day) : [...rule.days, day].sort();
    setSchedule(index, { days });
  }

  // --- Procesos ---------------------------------------------------------------------

  function setProcess(index: number, patch: Partial<ProcessRule>): void {
    if (!config) return;
    update({ processRules: config.processRules.map((r, i) => (i === index ? { ...r, ...patch } : r)) });
  }

  function addProcess(): void {
    const exe = newExe.trim();
    const preset = newExePreset || presets[0]?.id;
    if (!config || !exe || !preset) return;
    update({ processRules: [...config.processRules, { id: ruleId('p'), enabled: true, exe, preset }] });
    newExe = '';
  }

  const presetTitle = (id: string) => app.preset(id)?.title ?? '—';
</script>

{#snippet presetSelect(id: string, value: string, label: string, onchange: (id: string) => void)}
  <select
    {id}
    class="pf-input"
    aria-label={label}
    {value}
    onchange={(e) => {
      onchange(e.currentTarget.value);
    }}
  >
    {#if !app.preset(value)}<option {value} disabled>—</option>{/if}
    {#each presets as preset (preset.id)}<option value={preset.id}>{preset.title}</option>{/each}
  </select>
{/snippet}

{#if config}
  <div class="h-full overflow-y-auto px-8 pt-7 pb-10">
    <header class="mb-6">
      <h1 class="text-2xl font-semibold tracking-tight">{t('automation.title')}</h1>
      <p class="text-sm text-ink-muted">{t('automation.subtitle')}</p>
    </header>

    <div class="flex max-w-3xl flex-col gap-5">
      <fieldset class="grid grid-cols-2 gap-3">
        <legend class="pf-label mb-2">{t('automation.mode')}</legend>
        {#each [['manual', 'modeManual', 'modeManualHint'], ['automatic', 'modeAutomatic', 'modeAutomaticHint']] as const as [id, label, hint] (id)}
          <label
            class="pf-card flex cursor-pointer gap-3 p-4 transition-colors has-focus-visible:ring-2 has-focus-visible:ring-(--accent-ring)
              {mode === id ? 'border-accent bg-accent-soft' : 'hover:border-line-strong'}"
          >
            <input
              type="radio"
              name="mode"
              value={id}
              class="mt-1 accent-(--accent)"
              checked={mode === id}
              onchange={() => {
                void setMode(id);
              }}
            />
            <span>
              <span class="block text-sm font-semibold">{t(`automation.${label}`)}</span>
              <span class="block text-xs text-ink-muted">{t(`automation.${hint}`)}</span>
            </span>
          </label>
        {/each}
      </fieldset>

      {#if presets.length === 0}
        <p class="pf-card p-4 text-sm text-ink-muted">{t('automation.noPresets')}</p>
      {:else}
        <section class="pf-card flex flex-col gap-4 p-5" aria-labelledby="rotation-title">
          <div class="flex items-start gap-3">
            <Repeat size={18} class="mt-0.5 text-accent-ink" aria-hidden="true" />
            <div class="mr-auto">
              <h2 id="rotation-title" class="font-semibold">{t('automation.rotation')}</h2>
              <p class="text-xs text-ink-muted">{t('automation.rotationHint')}</p>
            </div>
            <Toggle
              checked={rotationOn}
              label={t('automation.rotationEnabled')}
              hideLabel
              onchange={(on: boolean) => void toggleRotation(on)}
            />
          </div>
          {#if rotationOn}
            <fieldset>
              <legend class="pf-label mb-2">{t('automation.rotationPresets')}</legend>
              <div class="grid grid-cols-2 gap-1.5">
                {#each presets as preset (preset.id)}
                  <label class="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm hover:bg-surface-2">
                    <input
                      type="checkbox"
                      class="accent-(--accent)"
                      checked={config.rotation.presets.includes(preset.id)}
                      onchange={(e) => {
                        toggleRotationPreset(preset.id, e.currentTarget.checked);
                      }}
                    />
                    <span class="truncate">{preset.title}</span>
                  </label>
                {/each}
              </div>
            </fieldset>
            <div class="grid grid-cols-2 gap-4">
              <div class="flex flex-col gap-1.5">
                <label for="rotation-interval" class="pf-label">{t('automation.rotationInterval')}</label>
                <input
                  id="rotation-interval"
                  type="number"
                  min="30"
                  max="86400"
                  class="pf-input"
                  aria-describedby="rotation-interval-hint"
                  value={config.rotation.intervalSecs}
                  onchange={(e) => {
                    const secs = Math.min(
                      86_400,
                      Math.max(30, Math.round(e.currentTarget.valueAsNumber || 30)),
                    );
                    e.currentTarget.value = String(secs);
                    update({ rotation: { ...config.rotation, intervalSecs: secs } });
                  }}
                />
                <p id="rotation-interval-hint" class="pf-hint">{t('automation.rotationIntervalHint')}</p>
              </div>
              <div class="flex flex-col gap-1.5">
                <label for="rotation-order" class="pf-label">{t('automation.rotationOrder')}</label>
                <select
                  id="rotation-order"
                  class="pf-input"
                  value={config.rotation.order}
                  onchange={(e) => {
                    update({
                      rotation: {
                        ...config.rotation,
                        order: e.currentTarget.value as 'sequential' | 'random',
                      },
                    });
                  }}
                >
                  <option value="sequential">{t('automation.orderSequential')}</option>
                  <option value="random">{t('automation.orderRandom')}</option>
                </select>
              </div>
            </div>
          {/if}
        </section>

        <section class="pf-card flex flex-col gap-4 p-5" aria-labelledby="schedules-title">
          <div class="flex items-start gap-3">
            <Calendar size={18} class="mt-0.5 text-accent-ink" aria-hidden="true" />
            <div class="mr-auto">
              <h2 id="schedules-title" class="font-semibold">{t('automation.schedules')}</h2>
              <p class="text-xs text-ink-muted">{t('automation.schedulesHint')}</p>
            </div>
            <button type="button" class="pf-btn pf-btn-secondary" onclick={addSchedule}>
              <Plus size={15} aria-hidden="true" />{t('automation.addSchedule')}
            </button>
          </div>
          {#each config.schedules as rule, i (rule.id)}
            <div class="flex flex-col gap-3 rounded-lg border border-line p-3">
              <div class="flex items-center gap-2">
                <Toggle
                  checked={rule.enabled}
                  label="{t('automation.enabled')}: {presetTitle(rule.preset)}"
                  hideLabel
                  onchange={(on: boolean) => {
                    setSchedule(i, { enabled: on });
                  }}
                />
                <div class="flex-1">
                  {@render presetSelect(`schedule-${rule.id}`, rule.preset, t('automation.preset'), (id) => {
                    setSchedule(i, { preset: id });
                  })}
                </div>
                <button
                  type="button"
                  class="pf-icon-btn hover:text-danger"
                  aria-label="{t('actions.remove')}: {presetTitle(rule.preset)}"
                  title={t('actions.remove')}
                  onclick={() => {
                    removeRule('schedules', rule.id);
                  }}><Trash size={15} /></button
                >
              </div>
              <div class="flex flex-wrap items-center gap-4">
                <div class="flex gap-1" role="group" aria-label={t('automation.days')}>
                  {#each i18n.list('automation.dayShort') as day, d (d)}
                    <button
                      type="button"
                      aria-pressed={rule.days.includes(d + 1)}
                      aria-label={i18n.list('automation.dayLong')[d]}
                      title={i18n.list('automation.dayLong')[d]}
                      class="size-8 rounded-md text-xs font-medium transition-colors {rule.days.includes(
                        d + 1,
                      )
                        ? 'bg-accent-fill text-on-accent'
                        : 'bg-surface-2 text-ink-muted hover:bg-surface-3'}"
                      onclick={() => {
                        toggleDay(i, rule, d + 1);
                      }}>{day}</button
                    >
                  {/each}
                </div>
                <label class="flex items-center gap-2 text-sm">
                  {t('automation.from')}
                  <input
                    type="time"
                    class="pf-input w-28"
                    value={toTime(rule.startMinute)}
                    onchange={(e) => {
                      setTime(i, 'startMinute', e.currentTarget);
                    }}
                  />
                </label>
                <label class="flex items-center gap-2 text-sm">
                  {t('automation.to')}
                  <input
                    type="time"
                    class="pf-input w-28"
                    value={toTime(rule.endMinute)}
                    onchange={(e) => {
                      setTime(i, 'endMinute', e.currentTarget);
                    }}
                  />
                </label>
                {#if rule.startMinute === rule.endMinute}
                  <span class="text-xs text-ink-muted">{t('automation.allDay')}</span>
                {/if}
              </div>
            </div>
          {:else}
            <p class="text-sm text-ink-faint">{t('automation.emptyRules')}</p>
          {/each}
        </section>

        <section class="pf-card flex flex-col gap-4 p-5" aria-labelledby="processes-title">
          <div class="flex items-start gap-3">
            <Cpu size={18} class="mt-0.5 text-accent-ink" aria-hidden="true" />
            <div class="mr-auto">
              <h2 id="processes-title" class="font-semibold">{t('automation.processes')}</h2>
              <p class="text-xs text-ink-muted">{t('automation.processesHint')}</p>
            </div>
          </div>
          {#each config.processRules as rule, i (rule.id)}
            <div class="flex items-center gap-2">
              <Toggle
                checked={rule.enabled}
                label="{t('automation.enabled')}: {rule.exe}"
                hideLabel
                onchange={(on: boolean) => {
                  setProcess(i, { enabled: on });
                }}
              />
              <input
                class="pf-input flex-1 font-mono"
                aria-label={t('automation.exe')}
                spellcheck="false"
                value={rule.exe}
                onchange={(e) => {
                  const exe = e.currentTarget.value.trim();
                  if (exe) setProcess(i, { exe });
                  else e.currentTarget.value = rule.exe;
                }}
              />
              <div class="w-56">
                {@render presetSelect(`process-${rule.id}`, rule.preset, t('automation.preset'), (id) => {
                  setProcess(i, { preset: id });
                })}
              </div>
              <button
                type="button"
                class="pf-icon-btn hover:text-danger"
                aria-label="{t('actions.remove')}: {rule.exe}"
                title={t('actions.remove')}
                onclick={() => {
                  removeRule('processRules', rule.id);
                }}><Trash size={15} /></button
              >
            </div>
          {/each}
          <form
            class="flex items-center gap-2 border-t border-line pt-4"
            onsubmit={(e) => {
              e.preventDefault();
              addProcess();
            }}
          >
            <input
              class="pf-input flex-1 font-mono"
              placeholder={t('automation.exe')}
              aria-label={t('automation.exe')}
              spellcheck="false"
              bind:value={newExe}
            />
            <div class="w-56">
              {@render presetSelect(
                'process-new',
                newExePreset || (presets[0]?.id ?? ''),
                t('automation.preset'),
                (id) => {
                  newExePreset = id;
                },
              )}
            </div>
            <button type="submit" class="pf-btn pf-btn-secondary" disabled={newExe.trim() === ''}>
              <Plus size={15} aria-hidden="true" />{t('automation.addProcess')}
            </button>
          </form>
          <div class="flex items-center gap-3">
            <label for="poll-secs" class="text-sm text-ink-muted">{t('automation.pollEvery')}</label>
            <input
              id="poll-secs"
              type="number"
              min="2"
              max="60"
              class="pf-input w-24"
              value={config.processPollSecs}
              onchange={(e) => {
                const secs = Math.min(60, Math.max(2, Math.round(e.currentTarget.valueAsNumber || 5)));
                e.currentTarget.value = String(secs);
                update({ processPollSecs: secs });
              }}
            />
          </div>
        </section>
      {/if}
    </div>
  </div>
{/if}
