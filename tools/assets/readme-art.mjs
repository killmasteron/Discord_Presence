// Banner animado del README (SVG con animación CSS; GitHub lo reproduce dentro de <img>).
//
//   node tools/assets/readme-art.mjs   → docs/img/hero.svg

import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { ICONS, iconSvg } from './preset-icons.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const W = 1280;
const H = 420;
const FONT = "'Segoe UI Variable Display','Segoe UI',Inter,system-ui,-apple-system,sans-serif";

/** Icono de un preset incluido, incrustado (sin referencias externas). */
function icon(key, x, y, size, extra = '') {
  const found = ICONS.find(([k]) => k === key);
  if (!found) throw new Error(key);
  const [, name, from, to] = found;
  const svg = iconSvg(name, from, to, size)
    .replace('<svg ', `<svg x="${String(x)}" y="${String(y)}" ${extra} `)
    .replaceAll('id="g"', `id="g-${key}"`)
    .replaceAll('url(#g)', `url(#g-${key})`)
    .replaceAll('id="h"', `id="h-${key}"`)
    .replaceAll('url(#h)', `url(#h-${key})`);
  return svg;
}

// Tarjeta «Escuchando» como la dibuja Discord, con la barra avanzando.
const cx = 700;
const cy = 92;
const card = `
  <g class="card">
    <rect x="${String(cx)}" y="${String(cy)}" width="500" height="236" rx="18" fill="#232428" stroke="#ffffff14"/>
    <text x="${String(cx + 26)}" y="${String(cy + 40)}" class="label">ESCUCHANDO A MÚSICA</text>
    ${icon('musica', cx + 26, cy + 60, 104, 'class="art"')}
    <text x="${String(cx + 150)}" y="${String(cy + 86)}" class="title">Música</text>
    <text x="${String(cx + 150)}" y="${String(cy + 114)}" class="line">Lo-fi para programar</text>
    <text x="${String(cx + 150)}" y="${String(cy + 140)}" class="line">Mi lista de reproducción</text>
    <rect x="${String(cx + 26)}" y="${String(cy + 190)}" width="448" height="6" rx="3" fill="#4e5058"/>
    <rect x="${String(cx + 26)}" y="${String(cy + 190)}" width="8" height="6" rx="3" fill="#f2f3f5">
      <animate attributeName="width" values="8;448" dur="9s" repeatCount="indefinite"/>
    </rect>
    <text x="${String(cx + 26)}" y="${String(cy + 220)}" class="time">0:00</text>
    <text x="${String(cx + 474)}" y="${String(cy + 220)}" class="time" text-anchor="end">3:30</text>
  </g>`;

// Iconos de otros presets flotando detrás de la tarjeta.
const floating = [
  ['gta-vi', 1140, 52, 74, 0],
  ['claude-code', 640, 300, 70, 1.2],
  ['vs-code', 1170, 300, 64, 2.1],
  ['serie', 606, 58, 56, 3],
]
  .map(
    ([key, x, y, size, delay]) =>
      `<g opacity="0.85">${icon(key, x, y, size)}<animateTransform attributeName="transform" type="translate" values="0 0;0 -10;0 0" dur="6s" begin="-${String(delay)}s" repeatCount="indefinite" calcMode="spline" keySplines="0.45 0 0.55 1;0.45 0 0.55 1"/></g>`,
  )
  .join('');

const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${String(W)}" height="${String(H)}" viewBox="0 0 ${String(W)} ${String(H)}" role="img" aria-label="PresenceForge: tu Discord Rich Presence, a tu manera">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#0d0f1c"/><stop offset="1" stop-color="#1a1440"/>
    </linearGradient>
    <radialGradient id="glow1" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#8e81ff" stop-opacity="0.55"/><stop offset="1" stop-color="#8e81ff" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="glow2" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#ff5fa2" stop-opacity="0.35"/><stop offset="1" stop-color="#ff5fa2" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="brand" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" stop-color="#c4bcff"/><stop offset="1" stop-color="#8e81ff"/>
    </linearGradient>
  </defs>
  <style>
    text { font-family: ${FONT}; }
    .name { font-size: 64px; font-weight: 700; fill: url(#brand); letter-spacing: -1px; }
    .tag { font-size: 25px; fill: #e6e4f5; }
    .sub { font-size: 17px; fill: #a9a6c4; }
    .chip { font-size: 15px; fill: #d9d5ff; font-weight: 600; }
    .label { font-size: 13px; font-weight: 700; fill: #f2f3f5; letter-spacing: 0.4px; }
    .title { font-size: 20px; font-weight: 600; fill: #f2f3f5; }
    .line { font-size: 17px; fill: #b5bac1; }
    .time { font-size: 13px; fill: #b5bac1; }
  </style>
  <rect width="${String(W)}" height="${String(H)}" rx="24" fill="url(#bg)"/>
  <ellipse cx="900" cy="140" rx="360" ry="220" fill="url(#glow1)">
    <animate attributeName="cx" values="880;940;880" dur="14s" repeatCount="indefinite"/>
  </ellipse>
  <ellipse cx="180" cy="380" rx="320" ry="200" fill="url(#glow2)">
    <animate attributeName="cx" values="200;140;200" dur="16s" repeatCount="indefinite"/>
  </ellipse>
  ${floating}
  ${card}
  <text x="72" y="150" class="name">PresenceForge</text>
  <text x="74" y="200" class="tag">Tu Discord Rich Presence, a tu manera.</text>
  <text x="74" y="236" class="sub">Diseña presencias con imágenes, botones y barra de progreso,</text>
  <text x="74" y="260" class="sub">y cámbialas a mano, por horario o según el programa abierto.</text>
  <g transform="translate(74 296)">
    <rect width="146" height="36" rx="18" fill="#ffffff12" stroke="#ffffff26"/>
    <circle cx="22" cy="18" r="5" fill="#23a55a">
      <animate attributeName="opacity" values="1;0.35;1" dur="2s" repeatCount="indefinite"/>
    </circle>
    <text x="36" y="23" class="chip">Sin tu token</text>
    <rect x="158" width="128" height="36" rx="18" fill="#ffffff12" stroke="#ffffff26"/>
    <text x="178" y="23" class="chip">Portable</text>
    <rect x="298" width="154" height="36" rx="18" fill="#ffffff12" stroke="#ffffff26"/>
    <text x="318" y="23" class="chip">Exe de 3,5 MB</text>
  </g>
</svg>
`;

writeFileSync(path.join(ROOT, 'docs/img/hero.svg'), svg);
console.log('docs/img/hero.svg');
