import { describe, expect, it } from 'vitest';

import { en } from './en';
import { es } from './es';
import { format, formatDuration, i18n, t } from './index.svelte';

type Tree = { readonly [key: string]: string | readonly string[] | Tree };

/** Todas las hojas: `ruta → texto o lista`. */
function leaves(tree: Tree, prefix = ''): Map<string, string | readonly string[]> {
  const out = new Map<string, string | readonly string[]>();
  for (const [key, value] of Object.entries(tree)) {
    const path = prefix + key;
    if (typeof value === 'string' || Array.isArray(value)) out.set(path, value);
    else for (const [k, v] of leaves(value as Tree, `${path}.`)) out.set(k, v);
  }
  return out;
}

const params = (text: string) => [...text.matchAll(/(?<!\{)\{(\w+)\}(?!\})/g)].map((m) => m[1] ?? '').sort();

describe('diccionarios', () => {
  const esLeaves = leaves(es);
  const enLeaves = leaves(en);

  it('tienen las mismas claves', () => {
    expect([...enLeaves.keys()].sort()).toEqual([...esLeaves.keys()].sort());
  });

  it('las listas tienen la misma longitud', () => {
    for (const [key, value] of esLeaves) {
      if (Array.isArray(value)) expect(enLeaves.get(key), key).toHaveLength(value.length);
    }
  });

  it('cada texto usa los mismos {parámetros} en los dos idiomas', () => {
    for (const [key, value] of esLeaves) {
      const other = enLeaves.get(key);
      const a = typeof value === 'string' ? [value] : [...value];
      const b = typeof other === 'string' ? [other] : [...(other ?? [])];
      a.forEach((text, i) => {
        expect(params(b[i] ?? ''), key).toEqual(params(text));
      });
    }
  });

  it('ningún texto está vacío', () => {
    for (const [key, value] of [...esLeaves, ...enLeaves]) {
      const texts = typeof value === 'string' ? [value] : [...value];
      for (const text of texts) expect(text.trim(), key).not.toBe('');
    }
  });
});

describe('formato', () => {
  it('sustituye solo los parámetros dados', () => {
    expect(format('{a} y {b}', { a: 1 })).toBe('1 y {b}');
    expect(format('sin nada')).toBe('sin nada');
  });

  it('cambia de idioma', () => {
    i18n.lang = 'en';
    expect(t('nav.library')).toBe('Library');
    i18n.lang = 'es';
    expect(t('nav.library')).toBe('Biblioteca');
  });

  it('duraciones', () => {
    expect(formatDuration(40_000)).toBe('40 s');
    expect(formatDuration(5 * 60_000)).toBe('5 min');
    expect(formatDuration(65 * 60_000)).toBe('1 h 05 min');
  });
});
