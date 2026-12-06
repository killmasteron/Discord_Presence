/**
 * Núcleo simulado en memoria para el navegador de Vite (`npm run dev` sin Tauri) y para
 * los tests de la UI. Imita los comandos y eventos con reglas simplificadas: la
 * validación real vive en Rust y aquí solo se reproduce lo necesario para ver la UI
 * funcionar (longitudes, URLs, botones y variables de plantilla).
 */
import type { ActivityTemplate } from '../bindings/ActivityTemplate';
import type { ActivityView } from '../bindings/ActivityView';
import type { Config } from '../bindings/Config';
import type { FieldTemplateIssue } from '../bindings/FieldTemplateIssue';
import type { IssueView } from '../bindings/IssueView';
import type { Preset } from '../bindings/Preset';
import type { PresetView } from '../bindings/PresetView';
import type { PreviewView } from '../bindings/PreviewView';
import type { Snapshot } from '../bindings/Snapshot';
import type { State } from '../bindings/State';
import type { StatusView } from '../bindings/StatusView';
import { emptyTemplate } from '../presets';
import type { Backend, Command, EventName, EventPayloads } from './tauri';

const on = <T>(value: T) => ({ enabled: true, value });

function builtin(key: string, title: string, name: string, details: string, state: string): Preset {
  const activity = emptyTemplate();
  activity.name = on(name);
  activity.details = on(details);
  activity.state = on(state);
  return {
    id: `p_mock_${key}`,
    title,
    tags: [],
    favorite: false,
    appId: null,
    builtin: { key, rev: 1, base: 'mock' },
    activity,
  };
}

export function defaultConfig(): Config {
  return {
    schema: 1,
    locale: 'system',
    theme: 'dark',
    accent: '#7c6cff',
    appId: null,
    closeToTray: true,
    showAvatar: false,
    showImages: false,
    onboardingDone: true,
    rotation: { enabled: false, presets: [], intervalSecs: 300, order: 'sequential' },
    schedules: [],
    processRules: [],
    processPollSecs: 5,
    shortcuts: { toggle: null, next: null },
  };
}

export interface MockOptions {
  config?: Partial<Config>;
  presets?: Preset[];
}

const pad = (n: number) => String(n).padStart(2, '0');
const utf16 = (s: string) => s.length;

function renderText(text: string, title: string, field: string, issues: FieldTemplateIssue[]): string {
  const now = new Date();
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const c = text.charAt(i);
    if ((c === '{' || c === '}') && text.charAt(i + 1) === c) {
      out += c;
      i++;
      continue;
    }
    if (c !== '{') {
      out += c;
      continue;
    }
    const end = text.indexOf('}', i);
    if (end < 0) {
      issues.push({ field, issue: { kind: 'unclosed' } });
      out += text.slice(i);
      break;
    }
    const inner = text.slice(i + 1, end).trim();
    i = end;
    if (inner === 'time') out += `${pad(now.getHours())}:${pad(now.getMinutes())}`;
    else if (inner === 'date')
      out += `${pad(now.getDate())}/${pad(now.getMonth() + 1)}/${String(now.getFullYear())}`;
    else if (inner === 'uptime') out += '0 min';
    else if (inner === 'counter') out += '1';
    else if (inner === 'preset') out += title;
    else if (inner.startsWith('random:')) {
      const options = inner.slice(7).split('|').filter(Boolean);
      if (options.length === 0) issues.push({ field, issue: { kind: 'emptyChoice' } });
      else out += options[0] ?? '';
    } else {
      issues.push({ field, issue: { kind: 'unknownVariable', name: inner } });
      out += `{${inner}}`;
    }
  }
  return out;
}

function issue(field: string, code: string, error: boolean, extra: Partial<IssueView> = {}): IssueView {
  return { field, code, error, min: null, max: null, actual: null, message: code, ...extra };
}

function checkText(field: string, text: string, issues: IssueView[]): void {
  const len = utf16(text.trim());
  if (len === 0) issues.push(issue(field, 'emptyOmitted', false));
  else if (len < 2) issues.push(issue(field, 'tooShort', true, { min: 2, actual: len }));
  else if (len > 128) issues.push(issue(field, 'tooLong', true, { max: 128, actual: len }));
}

function checkUrl(field: string, url: string, issues: IssueView[]): void {
  if (!/^https?:\/\/[^\s/@]+\.[^\s/@]+(\/\S*)?$/i.test(url)) issues.push(issue(field, 'invalidUrl', true));
  else if (url.toLowerCase().startsWith('http://')) issues.push(issue(field, 'insecureUrl', false));
}

/** Vista previa simplificada (ver el comentario del módulo). */
export function mockPreview(title: string, t: ActivityTemplate): PreviewView {
  const templateIssues: FieldTemplateIssue[] = [];
  const issues: IssueView[] = [];
  const text = (field: string, value: string) => renderText(value, title, field, templateIssues);
  const activity: ActivityView = {
    kind: t.kind,
    name: t.name.enabled ? text('name', t.name.value) : null,
    statusDisplay: t.statusDisplay.enabled ? t.statusDisplay.value : null,
    details: t.details.enabled
      ? { text: text('details', t.details.value), url: t.detailsUrl.enabled ? t.detailsUrl.value : null }
      : null,
    state: t.state.enabled
      ? { text: text('state', t.state.value), url: t.stateUrl.enabled ? t.stateUrl.value : null }
      : null,
    start:
      t.time.kind === 'none'
        ? null
        : t.time.kind === 'progress'
          ? Date.now() - t.time.positionSecs * 1000
          : Date.now(),
    end:
      t.time.kind === 'progress'
        ? Date.now() + (t.time.seconds - t.time.positionSecs) * 1000
        : t.time.kind === 'fixedDuration'
          ? Date.now() + t.time.seconds * 1000
          : null,
    largeImage: t.largeImage.enabled
      ? {
          image: t.largeImage.value.image,
          text: t.largeImage.value.text.enabled
            ? text('assets.large_text', t.largeImage.value.text.value)
            : null,
          url: t.largeImage.value.url.enabled ? t.largeImage.value.url.value : null,
        }
      : null,
    smallImage: t.smallImage.enabled
      ? {
          image: t.smallImage.value.image,
          text: t.smallImage.value.text.enabled
            ? text('assets.small_text', t.smallImage.value.text.value)
            : null,
          url: t.smallImage.value.url.enabled ? t.smallImage.value.url.value : null,
        }
      : null,
    party: t.party.enabled ? [t.party.value.current, t.party.value.max] : null,
    buttons: t.buttons
      .map((b, i) => ({ ...b, label: text(`buttons[${String(i)}].label`, b.label) }))
      .filter((b) => b.enabled)
      .map(({ label, url }) => ({ label, url })),
  };
  if (activity.name !== null) checkText('name', activity.name, issues);
  if (activity.details) checkText('details', activity.details.text, issues);
  if (activity.details?.url) checkUrl('details_url', activity.details.url, issues);
  if (activity.state) checkText('state', activity.state.text, issues);
  if (activity.state?.url) checkUrl('state_url', activity.state.url, issues);
  activity.buttons.forEach((b, i) => {
    checkText(`buttons[${String(i)}].label`, b.label, issues);
    checkUrl(`buttons[${String(i)}].url`, b.url, issues);
  });
  if (activity.buttons.length > 2) {
    issues.push(issue('buttons', 'tooManyButtons', true, { max: 2, actual: activity.buttons.length }));
  }
  const valid = !issues.some((i) => i.error);
  return {
    activity,
    valid,
    issues,
    templateIssues,
    payload: valid ? JSON.stringify({ type: 0, name: activity.name, details: activity.details?.text }) : '',
  };
}

/** Crea un backend simulado. */
export function createMockBackend(options: MockOptions = {}): Backend & {
  emit: (event: EventName, payload: unknown) => void;
  calls: { command: Command; args: Record<string, unknown> | undefined }[];
} {
  const config: Config = { ...defaultConfig(), ...options.config };
  let presets: Preset[] = options.presets ?? [
    builtin('claude-code', 'Claude Code', 'Claude Code', 'Programando con IA', 'Construyendo algo grande'),
    builtin('gta-vi', 'GTA VI', 'GTA VI', 'Explorando Leonida', 'Vice City'),
    builtin('x', 'X', 'X', 'Scrolleando el timeline', 'En X'),
  ];
  const state: State = {
    schema: 1,
    mode: 'manual',
    manualPreset: null,
    paused: false,
    persistentStarts: {},
    counters: {},
    window: null,
  };
  const undo: Preset[][] = [];
  const redo: Preset[][] = [];
  const listeners = new Map<EventName, Set<(payload: unknown) => void>>();
  const calls: { command: Command; args: Record<string, unknown> | undefined }[] = [];
  let next = 1;

  const status = (): StatusView => ({
    connection: config.appId ? { kind: 'presenceActive' } : { kind: 'idle' },
    user: null,
    rejection: null,
    effective:
      state.manualPreset && !state.paused && state.mode === 'manual'
        ? { id: state.manualPreset, source: 'manual', activatedMs: Date.now(), errors: [] }
        : null,
    rotationNextAt: null,
  });
  const snapshot = (): Snapshot => ({
    config: structuredClone(config),
    state: structuredClone(state),
    presets: presets.map((p): PresetView => ({
      ...structuredClone(p),
      builtinStatus: p.builtin ? 'original' : 'user',
    })),
    status: status(),
    canUndo: undo.length > 0,
    canRedo: redo.length > 0,
    dataDir: 'C:\\PresenceForge\\data',
    portable: true,
    version: '0.1.0',
  });
  const emit = (event: EventName, payload: unknown) => {
    for (const handler of listeners.get(event) ?? []) handler(payload);
  };
  const changed = () => {
    emit('snapshot', snapshot());
  };
  const edit = (fn: (list: Preset[]) => Preset[]) => {
    undo.push(structuredClone(presets));
    redo.length = 0;
    presets = fn(structuredClone(presets));
    changed();
  };
  const find = (id: unknown) => {
    const preset = presets.find((p) => p.id === id);
    if (!preset) throw new Error('el preset no existe');
    return preset;
  };

  const handlers: Partial<Record<Command, (args: Record<string, unknown>) => unknown>> = {
    get_snapshot: () => snapshot(),
    app_info: () => ({
      mica: false,
      systemLang: 'es',
      autostart: { enabled: false, disabledByUser: false, pathMatches: false },
    }),
    preset_create: ({ preset }) => {
      const id = `p_mock_${String(next++)}`;
      edit((list) => [...list, { ...(preset as Preset), id, builtin: null }]);
      return id;
    },
    preset_update: ({ preset }) => {
      const p = preset as Preset;
      find(p.id);
      if (p.title.trim() === '') throw new Error('el título no puede estar vacío');
      edit((list) =>
        list.map((x) => (x.id === p.id ? { ...p, builtin: x.builtin, favorite: x.favorite } : x)),
      );
      return null;
    },
    preset_delete: ({ id }) => {
      find(id);
      edit((list) => list.filter((p) => p.id !== id));
      if (state.manualPreset === id) state.manualPreset = null;
      return null;
    },
    preset_duplicate: ({ id, suffix }) => {
      const source = find(id);
      const copy = {
        ...structuredClone(source),
        id: `p_mock_${String(next++)}`,
        builtin: null,
        favorite: false,
      };
      copy.title = `${source.title} ${String(suffix)}`;
      edit((list) => {
        list.splice(list.findIndex((p) => p.id === id) + 1, 0, copy);
        return list;
      });
      return copy.id;
    },
    preset_reorder: ({ order }) => {
      const ids = order as string[];
      edit((list) =>
        ids.map((id) => list.find((p) => p.id === id)).filter((p): p is Preset => p !== undefined),
      );
      return null;
    },
    preset_set_favorite: ({ id, favorite }) => {
      edit((list) => list.map((p) => (p.id === id ? { ...p, favorite: Boolean(favorite) } : p)));
      return null;
    },
    preset_reset: () => null,
    presets_reset_builtin: () => 0,
    history_undo: () => {
      const prev = undo.pop();
      if (!prev) return false;
      redo.push(presets);
      presets = prev;
      changed();
      return true;
    },
    history_redo: () => {
      const nextState = redo.pop();
      if (!nextState) return false;
      undo.push(presets);
      presets = nextState;
      changed();
      return true;
    },
    presets_import: () => [],
    presets_export: () => true,
    render_preview: ({ title, activity }) => mockPreview(String(title), activity as ActivityTemplate),
    activate: ({ id }) => {
      find(id);
      state.mode = 'manual';
      state.manualPreset = id as string;
      state.paused = false;
      changed();
      return null;
    },
    deactivate: () => {
      state.manualPreset = null;
      changed();
      return null;
    },
    pause: () => {
      state.paused = true;
      changed();
      return null;
    },
    resume: () => {
      state.paused = false;
      changed();
      return null;
    },
    next_preset: () => null,
    set_mode: ({ mode }) => {
      state.mode = mode as State['mode'];
      changed();
      return null;
    },
    config_update: ({ config: next }) => {
      Object.assign(config, next);
      changed();
      return [];
    },
    shortcut_check: ({ text }) => {
      if (!/^((ctrl|alt|shift|super)\+)+[a-z0-9]+$/i.test(String(text))) throw new Error('atajo no válido');
      return null;
    },
    autostart_set: ({ enabled }) => ({ enabled: Boolean(enabled), disabledByUser: false, pathMatches: true }),
  };

  return {
    calls,
    emit,
    invoke<T>(command: Command, args?: Record<string, unknown>): Promise<T> {
      calls.push({ command, args });
      try {
        const handler = handlers[command];
        return Promise.resolve((handler ? handler(args ?? {}) : null) as T);
      } catch (error) {
        return Promise.reject(error instanceof Error ? error : new Error(String(error)));
      }
    },
    listen<E extends EventName>(event: E, handler: (payload: EventPayloads[E]) => void): Promise<() => void> {
      const set = listeners.get(event) ?? new Set();
      const wrapped = handler as (payload: unknown) => void;
      set.add(wrapped);
      listeners.set(event, set);
      return Promise.resolve(() => set.delete(wrapped));
    },
  };
}

export type MockBackend = ReturnType<typeof createMockBackend>;
