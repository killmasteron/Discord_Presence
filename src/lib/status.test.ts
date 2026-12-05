import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { describe, expect, it } from 'vitest';

import { es } from './i18n/es';
import { en } from './i18n/en';
import { i18n } from './i18n/index.svelte';
import { toastText } from './stores/app.svelte';
import { describeStatus, isAppId, issueText, LIMITS } from './status';

const read = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');

describe('sincronía con el núcleo', () => {
  it('los límites de la pantalla de Seguridad son los del limitador', () => {
    const limiter = read('../../crates/presenceforge-core/src/discord/limiter.rs');
    const secs = (name: string) =>
      Number(new RegExp(`const ${name}: Duration = Duration::from_secs\\((\\d+)\\)`).exec(limiter)?.[1]);
    const count = Number(/const MAX_PER_WINDOW: usize = (\d+);/.exec(limiter)?.[1]);
    expect(LIMITS).toEqual({
      maxPerWindow: count,
      windowSecs: secs('WINDOW'),
      backgroundSpacingSecs: secs('BACKGROUND_SPACING'),
    });
  });

  it('cada código de incidencia del núcleo tiene texto en los dos idiomas', () => {
    const view = read('../../crates/presenceforge-core/src/engine/view.rs');
    const codes = [...view.matchAll(/=> \{?\s*\("(\w+)",/g)].map((m) => m[1] ?? '');
    expect(codes.length).toBeGreaterThan(15);
    for (const code of codes) {
      expect(Object.keys(es.issues), code).toContain(code);
      expect(Object.keys(en.issues), code).toContain(code);
    }
  });

  it('cada código de aviso del núcleo y del shell tiene texto en los dos idiomas', () => {
    const sources = [
      '../../crates/presenceforge-core/src/engine/mod.rs',
      '../../src-tauri/src/app.rs',
      '../../src-tauri/src/commands.rs',
      '../../src-tauri/src/shortcuts.rs',
    ].map(read);
    const codes = new Set(
      // Literales camelCase de esos archivos: hoy solo son códigos de aviso.
      sources.flatMap((src) => [...src.matchAll(/"([a-z]+[A-Z][A-Za-z]+)"/g)].map((m) => m[1] ?? '')),
    );
    expect([...codes].sort()).toEqual(
      expect.arrayContaining([
        'autostartMoved',
        'builtinsUpdated',
        'importDone',
        'loadRecovered',
        'saveFailed',
      ]),
    );
    for (const code of codes) {
      expect(Object.keys(es.toasts), code).toContain(code);
      expect(Object.keys(en.toasts), code).toContain(code);
    }
  });
});

describe('avisos', () => {
  it('en español se usa el mensaje del núcleo; en inglés, el del código', () => {
    i18n.lang = 'es';
    expect(toastText('importDone', '2 preset(s) importados de a.pfpreset')).toBe(
      '2 preset(s) importados de a.pfpreset',
    );
    i18n.lang = 'en';
    expect(toastText('importDone', '2 preset(s) importados de a.pfpreset')).toBe('Presets imported');
    expect(toastText('desconocido', 'mensaje')).toBe('mensaje');
    expect(toastText(null, 'mensaje')).toBe('mensaje');
    i18n.lang = 'es';
  });
});

describe('textos de estado', () => {
  const base = { user: null, rejection: null, effective: null, rotationNextAt: null };

  it('cada estado de conexión tiene texto y tono', () => {
    expect(describeStatus({ ...base, connection: { kind: 'idle' } }, false).tone).toBe('neutral');
    expect(describeStatus({ ...base, connection: { kind: 'presenceActive' } }, false)).toMatchObject({
      tone: 'success',
      label: 'Presencia activa',
    });
    expect(
      describeStatus({ ...base, connection: { kind: 'discordNotFound', retryInMs: 2500 } }, false),
    ).toMatchObject({
      tone: 'warning',
      detail: 'Reintento en 3 s',
    });
    expect(describeStatus({ ...base, connection: { kind: 'invalidAppId' } }, false).tone).toBe('danger');
  });

  it('en pausa lo dice, salvo sin Application ID', () => {
    expect(describeStatus({ ...base, connection: { kind: 'connected' } }, true).label).toBe('En pausa');
    expect(describeStatus({ ...base, connection: { kind: 'idle' } }, true).label).toBe('Sin Application ID');
  });

  it('traduce incidencias con sus parámetros y usa el mensaje del núcleo si no conoce el código', () => {
    const issue = {
      field: 'details',
      code: 'tooLong',
      error: true,
      min: null,
      max: 128,
      actual: 130,
      message: 'x',
    };
    expect(issueText(issue)).toBe('Demasiado largo: 130 de 128 caracteres');
    expect(issueText({ ...issue, code: 'algoNuevo', message: 'mensaje del núcleo' })).toBe(
      'mensaje del núcleo',
    );
  });
});

describe('Application ID', () => {
  it('acepta solo 17–20 cifras', () => {
    expect(isAppId('1234567890123456789')).toBe(true);
    expect(isAppId('12345678901234567')).toBe(true);
    expect(isAppId('1234567890123456')).toBe(false);
    expect(isAppId('123456789012345678901')).toBe(false);
    expect(isAppId('12345678901234567a')).toBe(false);
    expect(isAppId(' 1234567890123456789')).toBe(false);
    expect(isAppId('01234567890123456789')).toBe(false);
    expect(isAppId('18446744073709551615')).toBe(true);
    expect(isAppId('18446744073709551616')).toBe(false);
  });
});
