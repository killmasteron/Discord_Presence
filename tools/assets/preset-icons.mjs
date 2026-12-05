// Imágenes de los presets incluidos: iconos propios (degradado + glifo de Lucide, ISC),
// sin logos de terceros. Se publican en `assets/presets/v1/` y los presets las enlazan por
// URL https (Discord las descarga; la app no).
//
//   node tools/assets/preset-icons.mjs   → assets/presets/v1/*.png (512 × 512)
//                                           src/lib/assets/presets/*.png (128 × 128)
//
// Las miniaturas van dentro de la UI para que la biblioteca y la vista previa muestren
// el icono sin descargar nada (la CSP solo admite imágenes propias y el CDN de Discord).
//
// Si cambia algún dibujo, súbelo a una carpeta nueva (`v2/`) y actualiza la URL base en
// `builtin.rs`: Discord guarda en caché las imágenes por URL.

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { chromium } from 'playwright';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const OUT = path.join(ROOT, 'assets/presets/v1');
const THUMBS = path.join(ROOT, 'src/lib/assets/presets');
const SIZE = 512;
const THUMB = 128;

/** [clave del preset, icono de Lucide, color inicial, color final] */
export const ICONS = [
  ['claude-code', 'square-terminal', '#f0875f', '#b8462c'],
  ['gta-vi', 'tree-palm', '#ff5fa2', '#ff9f43'],
  ['x', 'messages-square', '#475569', '#0f172a'],
  ['vs-code', 'code-xml', '#4f8df7', '#1d3fae'],
  ['musica', 'headphones', '#b06cf5', '#5b21b6'],
  ['estudiando', 'book-open', '#2dd4bf', '#0f766e'],
  ['reunion', 'video', '#818cf8', '#3730a3'],
  ['afk', 'moon-star', '#3b4a63', '#0b1120'],
  ['streameando', 'radio', '#f8616a', '#b4182b'],
  ['serie', 'tv-minimal-play', '#fbbf24', '#c2570c'],
];

/** Nodos SVG de un icono de Lucide (24 × 24, trazo). */
function lucide(name) {
  const file = path.join(ROOT, `node_modules/@lucide/svelte/dist/icons/${name}.svelte`);
  const match = /__iconData = (\{.*?\});\n/s.exec(readFileSync(file, 'utf8'));
  if (!match) throw new Error(`icono no encontrado: ${name}`);
  const data = JSON.parse(match[1]);
  return data.node
    .map(([tag, attrs]) => {
      const list = Object.entries(attrs)
        .map(([k, v]) => `${k}="${String(v)}"`)
        .join(' ');
      return `<${tag} ${list}/>`;
    })
    .join('');
}

export function iconSvg(icon, from, to, size = SIZE) {
  const glyph = 0.56 * size;
  const scale = glyph / 24;
  const offset = (size - glyph) / 2;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="${from}"/><stop offset="1" stop-color="${to}"/>
    </linearGradient>
    <radialGradient id="h" cx="0.3" cy="0.2" r="0.8">
      <stop offset="0" stop-color="#fff" stop-opacity="0.28"/><stop offset="0.6" stop-color="#fff" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="${size}" height="${size}" rx="${size * 0.22}" fill="url(#g)"/>
  <rect width="${size}" height="${size}" rx="${size * 0.22}" fill="url(#h)"/>
  <g transform="translate(${offset} ${offset}) scale(${scale})" fill="none" stroke="#fff"
     stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">${lucide(icon)}</g>
</svg>`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  mkdirSync(OUT, { recursive: true });
  mkdirSync(THUMBS, { recursive: true });
  const browser = await chromium.launch({ channel: 'msedge' });
  try {
    const page = await browser.newPage({ viewport: { width: SIZE, height: SIZE } });
    for (const [dir, size] of [
      [OUT, SIZE],
      [THUMBS, THUMB],
    ]) {
      for (const [key, icon, from, to] of ICONS) {
        await page.setContent(
          `<html><body style="margin:0;background:transparent">${iconSvg(icon, from, to, size)}</body></html>`,
        );
        const png = await page.locator('svg').screenshot({ omitBackground: true });
        writeFileSync(path.join(dir, `${key}.png`), png);
        console.log(path.relative(ROOT, path.join(dir, `${key}.png`)));
      }
    }
  } finally {
    await browser.close();
  }
}
