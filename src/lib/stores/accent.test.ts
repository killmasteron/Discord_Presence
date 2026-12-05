import { describe, expect, it } from 'vitest';

import { accentColors, isHexColor } from './ui.svelte';

const lum = (hex: string) => {
  const n = parseInt(hex.slice(1), 16);
  const [r = 0, g = 0, b = 0] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a: string, b: string) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return ((x ?? 0) + 0.05) / ((y ?? 0) + 0.05);
};

describe('color de acento', () => {
  it.each([
    '#7c6cff',
    '#5865f2',
    '#3ba55d',
    '#f0b232',
    '#eb459e',
    '#ed4245',
    '#00a8fc',
    '#ffffff',
    '#000000',
    '#ffff00',
  ])('%s siempre da texto con contraste AA', (accent) => {
    const { fill, on } = accentColors(accent);
    expect(isHexColor(fill)).toBe(true);
    expect(ratio(fill, on)).toBeGreaterThanOrEqual(4.5);
  });

  it('prefiere texto blanco oscureciendo un poco el acento por defecto', () => {
    expect(accentColors('#7c6cff').on).toBe('#ffffff');
  });

  it('valores no válidos usan el predeterminado', () => {
    expect(accentColors('rojo').on).toBe('#ffffff');
    expect(isHexColor('#12345')).toBe(false);
  });
});
