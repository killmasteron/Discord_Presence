// Capturas del README desde la release real, con datos ficticios: carpeta temporal,
// Application ID de prueba y el Discord simulado (usuario «simulado», sin avatar).
//
//   node tools/e2e/screenshots.mjs   → docs/img/*.png

import { spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright';

import { startMockDiscord } from './mock-discord.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const EXE = path.join(ROOT, 'target/release/presenceforge.exe');
const OUT = path.join(ROOT, 'docs/img');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

mkdirSync(OUT, { recursive: true });
const dataDir = mkdtempSync(path.join(tmpdir(), 'pf-shots-'));
const prefix = `\\\\.\\pipe\\pf-shots-${process.pid}-`;
const port = 9800 + (process.pid % 100);
const mock = await startMockDiscord(prefix);
const child = spawn(EXE, ['--data-dir', dataDir, '--pipe-prefix', prefix], {
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  stdio: 'ignore',
});

let browser;
try {
  for (let i = 0; i < 100 && !browser; i++) {
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => undefined);
    if (!browser) await sleep(200);
  }
  if (!browser) throw new Error('sin CDP');
  let page;
  for (let i = 0; i < 100 && !page; i++) {
    page = browser
      .contexts()[0]
      ?.pages()
      .find((p) => p.url().startsWith('http://tauri.localhost'));
    if (!page) await sleep(100);
  }
  if (!page) throw new Error('sin página');
  await page.getByRole('navigation').waitFor();
  const shot = async (name) => {
    await sleep(600);
    await page.screenshot({ path: path.join(OUT, `${name}.png`) });
  };
  const nav = (name) => page.getByRole('navigation').getByRole('button', { name }).click();

  await page.getByRole('dialog').waitFor();
  await shot('onboarding');
  await page.getByRole('button', { name: 'Continuar' }).click();
  await page.getByLabel('Application ID global').fill('1234567890123456789');
  await page.getByRole('button', { name: 'Continuar' }).click();
  await page.getByRole('radio').first().click();
  await page.getByRole('button', { name: 'Empezar' }).click();
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  await sleep(1500);
  await shot('biblioteca');

  await page.locator('[data-preset]').nth(1).getByRole('button', { name: 'Editar' }).click();
  await page.getByText('Listo para enviar').last().waitFor();
  await shot('editor');

  await nav('Automatización');
  await shot('automatizacion');
  await nav('Seguridad');
  await shot('seguridad');

  await nav('Ajustes');
  await page.getByLabel('Tema').selectOption('light');
  await nav('Biblioteca');
  await shot('biblioteca-claro');
  await nav('Ajustes');
  await page.getByLabel('Tema').selectOption('dark');

  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('quit_app')).catch(() => undefined);
  console.log(`Capturas en ${path.relative(ROOT, OUT)}`);
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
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
}
