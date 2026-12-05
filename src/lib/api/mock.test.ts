import { describe, expect, it } from 'vitest';

import { emptyTemplate, matches, newPreset, summary, toPreset } from '../presets';
import { createMockBackend, mockPreview } from './mock';
import { COMMANDS } from './tauri';

describe('núcleo simulado', () => {
  it('responde a todos los comandos', async () => {
    const mock = createMockBackend();
    const id = 'p_mock_x';
    const args: Partial<Record<(typeof COMMANDS)[number], Record<string, unknown>>> = {
      preset_create: { preset: newPreset('Nuevo') },
      preset_update: {
        preset: toPreset((await mock.invoke<{ presets: never[] }>('get_snapshot')).presets[0] as never),
        editKey: null,
      },
      preset_duplicate: { id, suffix: '(copia)' },
      preset_reorder: { order: [id] },
      preset_set_favorite: { id, favorite: true },
      preset_reset: { id },
      render_preview: { id, title: 'X', activity: emptyTemplate() },
      activate: { id },
      set_mode: { mode: 'automatic' },
      config_update: { config: {} },
      shortcut_check: { text: 'Ctrl+Alt+P' },
      autostart_set: { enabled: true },
      open_external: { url: 'https://example.com' },
      presets_export: { ids: [], includeAppId: false },
      preset_delete: { id: 'p_mock_gta-vi' },
    };
    for (const command of COMMANDS) {
      await expect(mock.invoke(command, args[command] ?? {}), command).resolves.not.toThrow();
    }
  });

  it('crear, deshacer y rehacer', async () => {
    const mock = createMockBackend();
    const id = await mock.invoke<string>('preset_create', { preset: newPreset('Nuevo') });
    expect(id).toMatch(/^p_mock_/);
    expect(await mock.invoke('history_undo')).toBe(true);
    expect((await mock.invoke<{ presets: unknown[] }>('get_snapshot')).presets).toHaveLength(3);
    expect(await mock.invoke('history_redo')).toBe(true);
    expect((await mock.invoke<{ presets: unknown[] }>('get_snapshot')).presets).toHaveLength(4);
  });

  it('los errores llegan como Error con mensaje', async () => {
    const mock = createMockBackend();
    await expect(mock.invoke('activate', { id: 'no_existe' })).rejects.toThrow('el preset no existe');
  });

  it('la vista previa marca longitudes, URLs y variables', () => {
    const t = emptyTemplate();
    t.details.value = 'x';
    t.state.value = 'Hola {nada}';
    t.buttons = [{ enabled: true, label: 'Web', url: 'ftp://x' }];
    const p = mockPreview('Título', t);
    expect(p.valid).toBe(false);
    expect(p.issues.map((i) => `${i.field}:${i.code}`)).toEqual(
      expect.arrayContaining(['details:tooShort', 'buttons[0].url:invalidUrl']),
    );
    expect(p.templateIssues).toEqual([{ field: 'state', issue: { kind: 'unknownVariable', name: 'nada' } }]);
  });
});

describe('utilidades de presets', () => {
  const preset = { ...newPreset('Programando'), tags: ['código'] };
  preset.activity.details.value = 'En Visual Studio Code';

  it('busca sin tildes y en etiquetas y textos', () => {
    expect(matches(preset, 'CODIGO')).toBe(true);
    expect(matches(preset, 'visual prog')).toBe(true);
    expect(matches(preset, 'gta')).toBe(false);
  });

  it('resume solo los campos activos y con texto', () => {
    expect(summary(preset)).toBe('En Visual Studio Code');
  });

  it('toPreset quita los campos de vista y respeta el orden del núcleo', () => {
    const view = { builtinStatus: 'user' as const, ...preset };
    expect(Object.keys(toPreset(view))).toEqual([
      'id',
      'title',
      'tags',
      'favorite',
      'appId',
      'builtin',
      'activity',
    ]);
  });
});
