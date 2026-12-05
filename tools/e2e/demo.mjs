// GIF de demostración del README, grabado desde la release real con datos ficticios
// (Discord simulado, Application ID de prueba). Necesita `ffmpeg` en el PATH.
//
//   node tools/e2e/demo.mjs   → docs/img/demo.gif

import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';

import { finishOnboarding, launchRelease, ROOT, sleep } from './launch.mjs';

const OUT = path.join(ROOT, 'docs/img/demo.gif');
const WIDTH = 880;
const FPS = 12;

const app = await launchRelease('demo');
const { page } = app;
const frames = [];
const work = mkdtempSync(path.join(tmpdir(), 'pf-demo-frames-'));
try {
  await finishOnboarding(page);
  await sleep(1200);

  // Grabación: el screencast de Chromium manda un fotograma por cada cambio en pantalla.
  const cdp = await page.context().newCDPSession(page);
  cdp.on('Page.screencastFrame', ({ data, metadata, sessionId }) => {
    frames.push({ data, at: metadata.timestamp });
    void cdp.send('Page.screencastFrameAck', { sessionId }).catch(() => undefined);
  });
  await cdp.send('Page.startScreencast', { format: 'png', everyNthFrame: 1 });
  const typeSlowly = (text) => page.keyboard.type(text, { delay: 55 });

  await sleep(1600); // biblioteca

  await page
    .getByRole('listitem', { name: 'Escuchando música' })
    .getByRole('button', { name: 'Editar' })
    .click();
  await page.getByText('Listo para enviar').last().waitFor();
  await sleep(2200); // la barra de progreso avanza

  const details = page.getByLabel('Primera línea', { exact: true });
  await details.click();
  await page.keyboard.press('Control+A');
  await typeSlowly('Lo-fi para programar');
  await sleep(1200);

  await page.locator('header').getByRole('button', { name: 'Activar', exact: true }).click();
  await page.locator('header').getByRole('button', { name: 'Activo', exact: true }).waitFor();
  await sleep(1800);

  await page.keyboard.press('Control+K');
  await sleep(400);
  await typeSlowly('gta');
  await sleep(700);
  await page.keyboard.press('Enter');
  await sleep(1800);

  await page.getByRole('navigation').getByRole('button', { name: 'Biblioteca' }).click();
  await sleep(2000);

  await cdp.send('Page.stopScreencast');
  if (frames.length < 2) throw new Error('sin fotogramas');

  // Lista de ffmpeg con la duración real de cada fotograma.
  const lines = [];
  frames.forEach((frame, i) => {
    const file = path.join(work, `f${String(i).padStart(5, '0')}.png`);
    writeFileSync(file, Buffer.from(frame.data, 'base64'));
    const next = frames[i + 1]?.at ?? frame.at + 1.5;
    lines.push(
      `file '${file.replaceAll('\\', '/')}'`,
      `duration ${Math.max(0.02, next - frame.at).toFixed(3)}`,
    );
  });
  lines.push(
    `file '${path.join(work, `f${String(frames.length - 1).padStart(5, '0')}.png`).replaceAll('\\', '/')}'`,
  );
  const list = path.join(work, 'list.txt');
  writeFileSync(list, lines.join('\n'));

  const filter =
    `fps=${String(FPS)},scale=${String(WIDTH)}:-1:flags=lanczos,split[a][b];` +
    '[a]palettegen=max_colors=160:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle';
  const ffmpeg = spawnSync(
    'ffmpeg',
    ['-y', '-loglevel', 'error', '-f', 'concat', '-safe', '0', '-i', list, '-vf', filter, '-loop', '0', OUT],
    { stdio: 'inherit' },
  );
  if (ffmpeg.status !== 0) throw new Error('ffmpeg falló');
  console.log(`${path.relative(ROOT, OUT)} (${String(frames.length)} fotogramas)`);
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  await app.close();
  rmSync(work, { recursive: true, force: true });
}
