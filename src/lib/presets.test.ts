import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

import { BUILTIN_IMAGE_BASE, imageSource, thumbnailFor } from './presets';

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

  it('las URL https se cargan solo si el ajuste lo permite', () => {
    const url = 'https://example.com/a.png?x=1';
    expect(imageSource(url, true)).toBe(url);
    expect(imageSource(url, false)).toBeNull();
    expect(imageSource(`${BUILTIN_IMAGE_BASE}musica.png`, false)).toMatch(/musica.*\.png/);
    expect(imageSource('http://example.com/a.png', true)).toBeNull();
    expect(imageSource('https://example.com/{counter}.png', true)).toBeNull();
    expect(imageSource('mi_asset', true)).toBeNull();
  });
});
