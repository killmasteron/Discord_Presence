import type { IssueView } from './bindings/IssueView';
import type { StatusView } from './bindings/StatusView';
import type { TemplateIssue } from './bindings/TemplateIssue';
import { type Key, t } from './i18n/index.svelte';

/**
 * Límites del limitador de `crates/presenceforge-core/src/discord/limiter.rs`, para la
 * pantalla de Seguridad. Un test comprueba que siguen coincidiendo.
 */
export const LIMITS = { maxPerWindow: 3, windowSecs: 20, backgroundSpacingSecs: 15 } as const;

export type Tone = 'neutral' | 'success' | 'warning' | 'danger' | 'progress';

export interface StatusLine {
  tone: Tone;
  label: string;
  detail: string | null;
}

const seconds = (ms: number | null) => (ms === null ? null : Math.max(1, Math.ceil(ms / 1000)));

/** Texto y tono del estado de conexión. */
export function describeStatus(status: StatusView | null, paused: boolean): StatusLine {
  if (!status) return { tone: 'progress', label: t('status.connecting'), detail: null };
  const c = status.connection;
  if (paused && c.kind !== 'idle') return { tone: 'neutral', label: t('status.paused'), detail: null };
  switch (c.kind) {
    case 'idle':
      return { tone: 'neutral', label: t('status.idle'), detail: null };
    case 'connecting': {
      const s = seconds(c.retryInMs);
      return {
        tone: 'progress',
        label: t('status.connecting'),
        detail: s === null ? null : t('status.retryIn', { seconds: s }),
      };
    }
    case 'discordNotFound':
      return {
        tone: 'warning',
        label: t('status.discordNotFound'),
        detail: t('status.retryIn', { seconds: seconds(c.retryInMs) ?? 0 }),
      };
    case 'connected':
      return { tone: 'success', label: t('status.connected'), detail: null };
    case 'presenceActive':
      return { tone: 'success', label: t('status.presenceActive'), detail: null };
    case 'rateLimited':
      return {
        tone: 'warning',
        label: t('status.rateLimited', { seconds: seconds(c.retryInMs) ?? 0 }),
        detail: null,
      };
    case 'invalidAppId':
      return { tone: 'danger', label: t('status.invalidAppId'), detail: null };
    case 'unsupportedVersion':
      return { tone: 'danger', label: t('status.unsupportedVersion'), detail: null };
  }
}

/** Mensaje de un problema de validación en el idioma de la UI. */
export function issueText(issue: IssueView): string {
  const key = `issues.${issue.code}` as Key;
  const text = t(key, {
    min: issue.min ?? '',
    max: issue.max ?? '',
    actual: issue.actual ?? '',
  });
  // Código desconocido para la UI: se usa el mensaje del núcleo.
  return text === key ? issue.message : text;
}

export function templateIssueText(issue: TemplateIssue): string {
  switch (issue.kind) {
    case 'unknownVariable':
      return t('editor.templateUnknown', { name: issue.name });
    case 'unclosed':
      return t('editor.templateUnclosed');
    case 'emptyChoice':
      return t('editor.templateEmptyChoice');
  }
}

/** Mayor Application ID posible: el núcleo lo guarda en un `u64`. */
const APP_ID_MAX = 18446744073709551615n;

/** ¿Es un Application ID válido? Las mismas reglas que el núcleo: 17–20 cifras, sin cero
 * inicial y dentro de un `u64`. */
export function isAppId(value: string): boolean {
  return /^[1-9]\d{16,19}$/.test(value) && BigInt(value) <= APP_ID_MAX;
}
