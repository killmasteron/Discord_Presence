// Arranca la release con datos ficticios para capturas y demos: carpeta temporal,
// Discord simulado con pipe propio (nunca el real) y Playwright conectado por CDP.

import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright';

import { startMockDiscord } from './mock-discord.mjs';

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const EXE = process.env.PF_EXE ?? path.join(ROOT, 'target/release/presenceforge.exe');
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Arranca la app; `close()` la cierra y borra la carpeta temporal. */
export async function launchRelease(tag) {
  const dataDir = mkdtempSync(path.join(tmpdir(), `pf-${tag}-`));
  const prefix = `\\\\.\\pipe\\pf-${tag}-${process.pid}-`;
  const port = 9800 + (process.pid % 100);
  const mock = await startMockDiscord(prefix);
  const child = spawn(EXE, ['--data-dir', dataDir, '--pipe-prefix', prefix], {
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
    stdio: 'ignore',
  });

  let browser;
  for (let i = 0; i < 100 && !browser; i++) {
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => undefined);
    if (!browser) await sleep(200);
  }
  let page;
  for (let i = 0; i < 100 && browser && !page; i++) {
    page = browser
      .contexts()[0]
      ?.pages()
      .find((p) => p.url().startsWith('http://tauri.localhost'));
    if (!page) await sleep(100);
  }

  const close = async () => {
    await page?.evaluate(() => window.__TAURI_INTERNALS__.invoke('quit_app')).catch(() => undefined);
    await browser?.close().catch(() => undefined);
    await sleep(1500);
    child.kill();
    await mock.close();
    await sleep(1500);
    try {
      rmSync(dataDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
    } catch {
      console.warn(`No se pudo borrar ${dataDir} (WebView2 aún la usa); bórrala a mano.`);
    }
  };
  if (!page) {
    await close();
    throw new Error('no se pudo conectar con la app por CDP');
  }
  await page.getByRole('navigation').waitFor();
  return { page, mock, close };
}

/** Pasa el asistente del primer arranque con un Application ID ficticio. */
export async function finishOnboarding(page) {
  await page.getByRole('dialog').waitFor();
  await page.getByRole('button', { name: 'Continuar' }).click();
  await page.getByLabel('Application ID global').fill('1234567890123456789');
  await page.getByRole('button', { name: 'Continuar' }).click();
  await page.getByRole('radio').first().click();
  await page.getByRole('button', { name: 'Empezar' }).click();
  await page.getByRole('dialog').waitFor({ state: 'detached' });
}
