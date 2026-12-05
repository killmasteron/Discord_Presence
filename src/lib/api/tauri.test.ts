import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { describe, expect, it } from 'vitest';

import { call, COMMANDS, isTauri } from './tauri';

const read = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');

describe('puente con Tauri', () => {
  it('no se cree dentro de Tauri en Node', () => {
    expect(isTauri()).toBe(false);
  });

  it('call() fuera de Tauri no lanza', async () => {
    await expect(call('ui_ready')).resolves.toBeUndefined();
  });

  it('la lista de comandos coincide con la allowlist de build.rs y el handler de main.rs', () => {
    const buildRs = read('../../../src-tauri/build.rs');
    const mainRs = read('../../../src-tauri/src/main.rs');
    const allowlist = [...buildRs.matchAll(/^\s+"([a-z_]+)",$/gm)].map((m) => m[1]);
    const handler = [...mainRs.matchAll(/commands::([a-z_]+),/g)].map((m) => m[1]);
    expect(allowlist).toEqual([...COMMANDS]);
    expect(handler).toEqual([...COMMANDS]);
  });

  it('cada comando tiene su permiso en capabilities/main.json', () => {
    const capability = JSON.parse(read('../../../src-tauri/capabilities/main.json')) as {
      permissions: string[];
    };
    for (const command of COMMANDS) {
      expect(capability.permissions).toContain(`allow-${command.replaceAll('_', '-')}`);
    }
  });
});
