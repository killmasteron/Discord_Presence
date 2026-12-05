import axe from 'axe-core';
import { expect } from 'vitest';
import { render } from 'vitest-browser-svelte';

import App from '../App.svelte';
import { setBackend } from '../lib/api';
import { createMockBackend, type MockOptions } from '../lib/api/mock';
import { app } from '../lib/stores/app.svelte';
import { toasts } from '../lib/stores/toasts.svelte';
import { ui } from '../lib/stores/ui.svelte';

/** Monta la aplicación completa sobre un núcleo simulado nuevo. */
export async function mountApp(options: MockOptions = {}) {
  const backend = createMockBackend(options);
  setBackend(backend);
  app.dispose();
  app.snapshot = null;
  app.info = null;
  app.loadError = null;
  ui.view = 'library';
  ui.selectedId = null;
  ui.paletteOpen = false;
  ui.wizardOpen = false;
  ui.confirmRequest = null;
  toasts.clear();
  const screen = await render(App);
  await expect.poll(() => app.ready).toBe(true);
  return { backend, screen };
}

/** Infracciones WCAG 2.1 A/AA de axe en el documento. */
export async function axeViolations(): Promise<string[]> {
  const result = await axe.run(document.body, {
    runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] },
    resultTypes: ['violations'],
  });
  return result.violations.map(
    (v) => `${v.id} (${v.impact ?? '?'}): ${v.nodes.map((n) => n.target.join(' ')).join(' | ')}`,
  );
}

export const sleep = (ms: number) =>
  new Promise<void>((resolve) => {
    setTimeout(resolve, ms);
  });
