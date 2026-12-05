import { en } from './en';
import { type Dict, es } from './es';

export type Lang = 'es' | 'en';

type Path<T, P extends string = ''> = {
  [K in keyof T & string]: T[K] extends string
    ? `${P}${K}`
    : T[K] extends readonly string[]
      ? never
      : Path<T[K], `${P}${K}.`>;
}[keyof T & string];

type ListPath<T, P extends string = ''> = {
  [K in keyof T & string]: T[K] extends string
    ? never
    : T[K] extends readonly string[]
      ? `${P}${K}`
      : ListPath<T[K], `${P}${K}.`>;
}[keyof T & string];

/** Clave de un texto (`'library.title'`). */
export type Key = Path<Dict>;
/** Clave de una lista de textos (`'automation.dayShort'`). */
export type ListKey = ListPath<Dict>;

const dictionaries: Record<Lang, Dict> = { es, en };

function lookup(dict: Dict, key: string): unknown {
  let node: unknown = dict;
  for (const part of key.split('.')) {
    if (node === null || typeof node !== 'object') return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  return node;
}

/** Sustituye `{nombre}` por su valor; los marcadores sin valor se dejan tal cual. */
export function format(text: string, params?: Record<string, string | number>): string {
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined ? match : String(value);
  });
}

class I18n {
  lang = $state<Lang>('es');

  t(key: Key, params?: Record<string, string | number>): string {
    const value = lookup(dictionaries[this.lang], key);
    return typeof value === 'string' ? format(value, params) : key;
  }

  list(key: ListKey, params?: Record<string, string | number>): string[] {
    const value = lookup(dictionaries[this.lang], key);
    return Array.isArray(value) ? value.map((v: string) => format(v, params)) : [];
  }

  /** Locale de `Intl` del idioma actual. */
  get locale(): string {
    return this.lang === 'es' ? 'es-ES' : 'en-US';
  }
}

export const i18n = new I18n();

/** Atajo reactivo: dentro de una plantilla se vuelve a evaluar al cambiar de idioma. */
export function t(key: Key, params?: Record<string, string | number>): string {
  return i18n.t(key, params);
}

/** Duración legible (`5 min`, `1 h 05 min`, `40 s`). */
export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  if (total < 60) return t('time.seconds', { n: total });
  const minutes = Math.floor(total / 60);
  if (minutes < 60) return t('time.minutes', { n: minutes });
  return t('time.hours', { h: Math.floor(minutes / 60), m: String(minutes % 60).padStart(2, '0') });
}

export { dictionaries };
