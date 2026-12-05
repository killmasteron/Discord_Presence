// Capturas del README desde la release real, con datos ficticios: carpeta temporal,
// Application ID de prueba y el Discord simulado (usuario «simulado», sin avatar).
//
//   node tools/e2e/screenshots.mjs   → docs/img/*.png

import { mkdirSync } from 'node:fs';
import path from 'node:path';

import { finishOnboarding, launchRelease, ROOT, sleep } from './launch.mjs';

const OUT = path.join(ROOT, 'docs/img');
mkdirSync(OUT, { recursive: true });

const app = await launchRelease('shots');
const { page } = app;
try {
  const shot = async (name) => {
    await sleep(600);
    await page.screenshot({ path: path.join(OUT, `${name}.png`) });
  };
  const nav = (name) => page.getByRole('navigation').getByRole('button', { name }).click();

  await page.getByRole('dialog').waitFor();
  await shot('onboarding');
  await finishOnboarding(page);
  await sleep(1500);
  await shot('biblioteca');

  // El editor con «Reproduciendo»: la barra de progreso en la vista previa.
  await page
    .getByRole('listitem', { name: 'Escuchando música' })
    .getByRole('button', { name: 'Editar' })
    .click();
  await page.getByText('Listo para enviar').last().waitFor();
  await sleep(4000);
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
  console.log(`Capturas en ${path.relative(ROOT, OUT)}`);
} catch (error) {
  console.error(error);
  process.exitCode = 1;
} finally {
  await app.close();
}
