// E2E contra el exe release (D-053): Playwright por CDP a la WebView2 y un Discord
// simulado en un pipe propio. Nunca toca el Discord real (`--pipe-prefix`) ni los datos
// del usuario (`--data-dir` temporal).
//
//   node tools/e2e/run.mjs [ruta\presenceforge.exe]

import { spawn, execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright';

import { startMockDiscord } from './mock-discord.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const EXE = path.resolve(process.argv[2] ?? path.join(ROOT, 'target/release/presenceforge.exe'));
// ID ficticio: el mismo que usan las pruebas del núcleo.
const APP_ID = '1234567890123456789';
// Campos que la app puede mandar dentro de `activity` (espec. §3, D-006).
const ALLOWED = new Set([
  'type',
  'name',
  'status_display_type',
  'details',
  'details_url',
  'state',
  'state_url',
  'timestamps',
  'assets',
  'party',
  'buttons',
  'instance',
]);
const MIN_SPACING_MS = 5_000;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
let failed = false;

async function step(name, fn) {
  const t0 = Date.now();
  try {
    await fn();
    results.push(`  ✔ ${name} (${Date.now() - t0} ms)`);
  } catch (error) {
    failed = true;
    results.push(`  ✘ ${name}: ${error instanceof Error ? error.message : String(error)}`);
    throw error;
  }
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function until(fn, message, timeout = 25_000) {
  const end = Date.now() + timeout;
  for (;;) {
    const value = await fn();
    if (value) return value;
    if (Date.now() > end) throw new Error(`tiempo agotado: ${message}`);
    await sleep(100);
  }
}

function running() {
  const out = execFileSync('tasklist', ['/FI', 'IMAGENAME eq presenceforge.exe', '/FO', 'CSV', '/NH'], {
    encoding: 'utf8',
  });
  return out.includes('presenceforge.exe');
}

// --- preparación ---------------------------------------------------------------------

if (!existsSync(EXE)) {
  console.error(`No existe ${EXE}. Compila antes la release (ver docs/TESTING.md).`);
  process.exit(2);
}
// La instancia única redirige un segundo arranque a la que ya esté abierta: con otra
// PresenceForge en marcha la prueba hablaría con ella.
if (running()) {
  console.error('Hay una PresenceForge abierta. Ciérrala (también desde la bandeja) y repite.');
  process.exit(2);
}

const dataDir = mkdtempSync(path.join(tmpdir(), 'pf-e2e-'));
const prefix = `\\\\.\\pipe\\pf-e2e-${process.pid}-`;
const port = 9300 + (process.pid % 500);
const mock = await startMockDiscord(prefix);
const env = { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` };
const args = ['--data-dir', dataDir, '--pipe-prefix', prefix];

/** @type {import('node:child_process').ChildProcess} */
let child = spawn(EXE, args, { env, stdio: 'ignore' });
let exited = false;
child.on('exit', () => {
  exited = true;
});

const pageErrors = [];

async function connect() {
  const browser = await until(
    () => chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => null),
    'la WebView2 no abre el puerto de depuración',
    20_000,
  );
  const page = await until(
    () =>
      browser
        .contexts()[0]
        ?.pages()
        .find((p) => p.url().startsWith('http://tauri.localhost')),
    'no aparece la página de la app',
    10_000,
  );
  page.on('console', (m) => {
    if (m.type() === 'error') pageErrors.push(m.text());
  });
  page.on('pageerror', (e) => pageErrors.push(e.message));
  await page.getByRole('navigation').waitFor({ timeout: 10_000 });
  return { browser, page };
}

function checkActivity(frame) {
  const activity = frame.body.args?.activity;
  assert(frame.body.cmd === 'SET_ACTIVITY', 'comando distinto de SET_ACTIVITY');
  assert(typeof frame.body.args?.pid === 'number', 'falta el pid');
  if (activity) {
    const extra = Object.keys(activity).filter((k) => !ALLOWED.has(k));
    assert(extra.length === 0, `campos no admitidos: ${extra.join(', ')}`);
  }
  return activity;
}

let { browser, page } = { browser: null, page: null };

try {
  await step('arranque y conexión por CDP', async () => {
    ({ browser, page } = await connect());
  });

  await step('onboarding: Application ID y activar un preset', async () => {
    await page.getByRole('dialog').waitFor();
    await page.getByRole('button', { name: 'Continuar' }).click();
    await page.getByLabel('Application ID global').fill(APP_ID);
    await page.getByRole('button', { name: 'Continuar' }).click();
    await page.getByRole('radio').first().click();
    await page.getByRole('button', { name: 'Empezar' }).click();
    await until(() => mock.activities().length >= 1, 'no llega el primer SET_ACTIVITY');
    const [hello] = mock.handshakes();
    assert(hello?.v === 1 && hello.client_id === APP_ID, `handshake inesperado: ${JSON.stringify(hello)}`);
    const activity = checkActivity(mock.activities()[0]);
    assert(activity && activity.type !== undefined, 'la primera actividad está vacía');
  });

  await step('crear y editar un preset; vista previa', async () => {
    await page.getByRole('navigation').getByRole('button', { name: 'Biblioteca' }).click();
    await page.getByRole('button', { name: 'Nuevo preset' }).first().click();
    await page.getByLabel('Nombre en la biblioteca').fill('Prueba E2E');
    await page.getByLabel('Primera línea', { exact: true }).fill('Probando E2E');
    await page.getByLabel('Segunda línea', { exact: true }).fill('Desde Playwright');
    await page.getByText('Guardado').waitFor();
    await page.getByRole('heading', { level: 1, name: 'Prueba E2E' }).waitFor();
    await page.getByText('Listo para enviar').last().waitFor();
    await page
      .getByRole('complementary', { name: 'Vista previa' })
      .getByText('Probando E2E')
      .first()
      .waitFor();
  });

  await step('activar desde el editor: payload y espaciado', async () => {
    const before = mock.activities().length;
    await page.locator('header').getByRole('button', { name: 'Activar', exact: true }).click();
    const frame = await until(
      () =>
        mock
          .activities()
          .slice(before)
          .find((f) => f.body.args?.activity?.details === 'Probando E2E'),
      'no llega la actividad del preset nuevo',
    );
    const activity = checkActivity(frame);
    assert(activity.state === 'Desde Playwright', `state = ${activity.state}`);
    const sends = mock.activities();
    for (let i = 1; i < sends.length; i++) {
      const gap = sends[i].at - sends[i - 1].at;
      assert(gap >= MIN_SPACING_MS - 100, `dos envíos a ${gap} ms`);
    }
    await page.locator('header').getByRole('button', { name: 'Activo', exact: true }).waitFor();
  });

  await step('restablecer los presets incluidos', async () => {
    await page.getByRole('navigation').getByRole('button', { name: 'Ajustes' }).click();
    await page.getByRole('button', { name: 'Restablecer' }).click();
    await page.getByText(/presets restablecidos/).waitFor();
  });

  await step('desactivar limpia la presencia', async () => {
    const before = mock.activities().length;
    await page.getByRole('button', { name: 'Desactivar' }).first().click();
    const frame = await until(
      () =>
        mock
          .activities()
          .slice(before)
          .find((f) => f.body.args?.activity === null),
      'no llega el SET_ACTIVITY vacío',
    );
    checkActivity(frame);
  });

  await step('reactivar desde la biblioteca', async () => {
    const before = mock.activities().length;
    await page.getByRole('navigation').getByRole('button', { name: 'Biblioteca' }).click();
    await page.getByRole('listitem', { name: 'Prueba E2E' }).getByRole('button', { name: 'Activar' }).click();
    await until(
      () =>
        mock
          .activities()
          .slice(before)
          .find((f) => f.body.args?.activity?.details === 'Probando E2E'),
      'no vuelve la actividad',
    );
  });

  let closedAt = 0;
  await step('cerrar a la bandeja mantiene la presencia', async () => {
    const closed = new Promise((resolve) => browser.on('disconnected', resolve));
    closedAt = Date.now();
    await page.getByRole('button', { name: 'Cerrar', exact: true }).click();
    await Promise.race([closed, sleep(8_000)]);
    await sleep(2_000);
    assert(!exited, 'el proceso terminó al cerrar la ventana');
    const cleared = mock.activities().filter((f) => f.at >= closedAt && f.body.args?.activity === null);
    assert(cleared.length === 0, 'cerrar la ventana limpió la presencia');
  });

  await step('volver: segunda instancia abre la ventana con el estado intacto', async () => {
    const second = spawn(EXE, args, { env, stdio: 'ignore' });
    await new Promise((resolve) => second.on('exit', resolve));
    ({ browser, page } = await connect());
    await page
      .getByRole('listitem', { name: 'Prueba E2E' })
      .getByRole('button', { name: 'Activo' })
      .waitFor({ timeout: 10_000 });
  });

  await step('salir limpia la presencia y cierra el proceso', async () => {
    const before = mock.activities().length;
    await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('quit_app')).catch(() => undefined);
    await until(() => exited, 'el proceso no termina', 10_000);
    const cleared = mock
      .activities()
      .slice(before)
      .some((f) => f.body.args?.activity === null);
    assert(cleared, 'al salir no se envió el SET_ACTIVITY vacío');
  });

  await step('solo SET_ACTIVITY y ningún error en la consola', async () => {
    assert(mock.unexpected().length === 0, `mensajes inesperados: ${JSON.stringify(mock.unexpected())}`);
    assert(pageErrors.length === 0, `errores: ${pageErrors.join(' | ')}`);
  });
} catch {
  // El paso ya quedó anotado.
} finally {
  await browser?.close().catch(() => undefined);
  if (!exited) child.kill();
  await sleep(500);
  await mock.close();
  rmSync(dataDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
}

console.log(`E2E contra ${path.relative(ROOT, EXE)}`);
console.log(results.join('\n'));
console.log(`SET_ACTIVITY recibidos: ${mock.activities().length} · conexiones: ${mock.connections}`);
process.exit(failed ? 1 : 0);
