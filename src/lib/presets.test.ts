import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

import { BUILTIN_IMAGE_BASE, thumbnailFor } from './presets';

describe('imágenes de los presets incluidos', () => {
  it('la URL base coincide con la del núcleo', () => {
    const rust = readFileSync('crates/presenceforge-core/src/builtin.rs', 'utf8');
    const match = /pub const IMAGE_BASE: &str =\s*"([^"]+)"/.exec(rust);
    expect(`${match?.[1] ?? ''}/`).toBe(BUILTIN_IMAGE_BASE);
  });

  it('solo hay miniatura para las imágenes incluidas', () => {
    expect(thumbnailFor(`${BUILTIN_IMAGE_BASE}musica.png`)).toMatch(/musica.*\.png/);
    expect(thumbnailFor(`${BUILTIN_IMAGE_BASE}no-existe.png`)).toBeNull();
    expect(thumbnailFor(`${BUILTIN_IMAGE_BASE}../x.png`)).toBeNull();
    expect(thumbnailFor('https://example.com/musica.png')).toBeNull();
    expect(thumbnailFor('mi_asset')).toBeNull();
  });
});
