import type { Theme } from '../bindings/Theme';

export type View = 'library' | 'editor' | 'automation' | 'settings' | 'security';
export const VIEWS: readonly View[] = ['library', 'editor', 'automation', 'settings', 'security'];

export interface ConfirmRequest {
  title: string;
  body: string;
  confirmLabel: string;
  danger: boolean;
  resolve: (ok: boolean) => void;
}

class UiStore {
  view = $state<View>('library');
  selectedId = $state<string | null>(null);
  paletteOpen = $state(false);
  wizardOpen = $state(false);
  confirmRequest = $state<ConfirmRequest | null>(null);
  /** Tema del sistema (para `theme: system`). */
  systemDark = $state(true);
  /** Guarda ya los cambios pendientes del editor (Ctrl+S, antes de deshacer o salir). */
  flushEditor: (() => Promise<void>) | null = null;

  open(view: View): void {
    this.view = view;
  }

  edit(id: string): void {
    this.selectedId = id;
    this.view = 'editor';
  }

  /** Pide confirmación con un diálogo propio (no `window.confirm`). */
  confirm(request: Omit<ConfirmRequest, 'resolve'>): Promise<boolean> {
    this.confirmRequest?.resolve(false);
    return new Promise((resolve) => {
      this.confirmRequest = { ...request, resolve };
    });
  }

  answer(ok: boolean): void {
    const request = this.confirmRequest;
    this.confirmRequest = null;
    request?.resolve(ok);
  }

  resolvedTheme(theme: Theme): 'dark' | 'light' {
    if (theme === 'system') return this.systemDark ? 'dark' : 'light';
    return theme;
  }
}

export const ui = new UiStore();

const HEX = /^#([0-9a-f]{6})$/i;

const luminance = (rgb: readonly number[]) => {
  const [r = 0, g = 0, b = 0] = rgb.map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
const hex = (rgb: readonly number[]) =>
  `#${rgb.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;

/**
 * Relleno y texto para superficies de acento con contraste AA (4,5:1). Se oscurece el
 * acento hasta un 30 % para poder usar texto blanco; si no basta (acentos claros), el
 * texto pasa a casi negro sobre el acento tal cual.
 */
export function accentColors(color: string): { fill: string; on: string } {
  const match = HEX.exec(color);
  if (!match?.[1]) return { fill: '#6a5ae6', on: '#ffffff' };
  const n = parseInt(match[1], 16);
  const rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  for (let step = 0; step <= 30; step += 2) {
    const shaded = rgb.map((v) => v * (1 - step / 100));
    if (contrast(luminance(shaded), 1) >= 4.5) return { fill: hex(shaded), on: '#ffffff' };
  }
  return { fill: hex(rgb), on: '#111111' };
}

/** La superficie más exigente de cada tema (sobre ella también se ven las demás). */
const WORST_SURFACE = { light: '#e3e6ec', dark: '#262a35' } as const;

/**
 * Acento como «tinta»: texto, iconos e indicador de foco. Se aclara (tema oscuro) u
 * oscurece (claro) hasta tener 4,5:1 frente a todas las superficies del tema, lo que
 * cubre también el 3:1 que pide el foco (WCAG 1.4.11).
 */
export function accentInk(color: string, theme: 'dark' | 'light'): string {
  const match = HEX.exec(color) ?? HEX.exec('#7c6cff');
  const n = parseInt(match?.[1] ?? '7c6cff', 16);
  const rgb = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  const surface = parseInt(WORST_SURFACE[theme].slice(1), 16);
  const bg = luminance([(surface >> 16) & 255, (surface >> 8) & 255, surface & 255]);
  const target = theme === 'dark' ? 255 : 0;
  for (let step = 0; step <= 100; step += 2) {
    const mixed = rgb.map((v) => v + (target - v) * (step / 100));
    if (contrast(luminance(mixed), bg) >= 4.5) return hex(mixed);
  }
  return theme === 'dark' ? '#ffffff' : '#000000';
}

export function isHexColor(value: string): boolean {
  return HEX.test(value);
}

/** Aplica tema, acento y Mica al documento. */
export function applyAppearance(theme: 'dark' | 'light', accent: string, mica: boolean): void {
  const root = document.documentElement;
  root.dataset['theme'] = theme;
  root.classList.toggle('mica', mica);
  if (isHexColor(accent)) {
    const { fill, on } = accentColors(accent);
    root.style.setProperty('--accent', accent);
    root.style.setProperty('--accent-fill', fill);
    root.style.setProperty('--on-accent', on);
    root.style.setProperty('--accent-ink', accentInk(accent, theme));
  }
}
