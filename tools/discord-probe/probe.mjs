#!/usr/bin/env node
/**
 * PresenceForge · Sonda de verificación empírica del IPC local de Discord (fase 1).
 *
 * QUÉ HACE
 *   Se conecta únicamente al named pipe local del cliente de escritorio de Discord
 *   (\\?\pipe\discord-ipc-0 … 9), hace el handshake con un Application ID público del
 *   Developer Portal y envía SET_ACTIVITY con una batería de casos para descubrir qué campos
 *   y límites acepta HOY el cliente real. Guarda un informe JSON sin datos personales: del
 *   evento READY solo se conservan `config` y los NOMBRES de los campos de `user`.
 *
 * QUÉ NO HACE
 *   No usa tokens, no abre conexiones de red, no lee archivos, memoria ni procesos de Discord.
 *   Es el mismo mecanismo oficial que usa cualquier juego con Rich Presence.
 *
 * USO
 *   node tools/discord-probe/probe.mjs --client-id <APPLICATION_ID> [opciones]
 *   node tools/discord-probe/probe.mjs --self-test
 *   (ejecuta --help para ver todas las opciones)
 *
 * Herramienta de investigación: no forma parte de la app ni del binario final.
 */
import net from 'node:net';
import { randomUUID } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve as resolvePath } from 'node:path';
import process from 'node:process';
import { createInterface } from 'node:readline/promises';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const OP = Object.freeze({ HANDSHAKE: 0, FRAME: 1, CLOSE: 2, PING: 3, PONG: 4 });
const MAX_FRAME_BYTES = 1024 * 1024;
const SUITES = Object.freeze(['validation', 'features', 'all', 'showcase', 'ratelimit', 'clear']);
const PROBE_VERSION = 1;

let interrupted = false;

// ───────────────────────────── Protocolo ─────────────────────────────

/** Codifica un frame completo (cabecera LE + JSON) en UN único buffer: escribir por partes rompe el pipe. */
function encodeFrame(op, payload) {
  const body = Buffer.from(JSON.stringify(payload), 'utf8');
  const frame = Buffer.alloc(8 + body.length);
  frame.writeUInt32LE(op, 0);
  frame.writeUInt32LE(body.length, 4);
  body.copy(frame, 8);
  return frame;
}

/** Reensambla frames a partir de trozos arbitrarios del stream (frames partidos o varios pegados). */
class FrameReader {
  #buf = Buffer.alloc(0);

  push(chunk) {
    this.#buf = this.#buf.length > 0 ? Buffer.concat([this.#buf, chunk]) : chunk;
    const frames = [];
    while (this.#buf.length >= 8) {
      const op = this.#buf.readUInt32LE(0);
      const len = this.#buf.readUInt32LE(4);
      if (len > MAX_FRAME_BYTES) throw new Error(`frame demasiado grande (${len} bytes)`);
      if (this.#buf.length < 8 + len) break;
      const text = this.#buf.subarray(8, 8 + len).toString('utf8');
      this.#buf = this.#buf.subarray(8 + len);
      let data;
      try {
        data = text.length > 0 ? JSON.parse(text) : null;
      } catch {
        data = { _unparseable: text };
      }
      frames.push({ op, data });
    }
    return frames;
  }
}

/** Conexión con cola de frames; responde PING→PONG automáticamente. */
class IpcConnection {
  #socket;
  #reader = new FrameReader();
  #queue = [];
  #waiters = [];
  #error = null;

  constructor(socket) {
    this.#socket = socket;
    socket.on('data', (chunk) => {
      let frames;
      try {
        frames = this.#reader.push(chunk);
      } catch (e) {
        this.#fail(e);
        socket.destroy();
        return;
      }
      for (const f of frames) {
        if (f.op === OP.PING) {
          this.send(OP.PONG, f.data ?? {});
          continue;
        }
        const waiter = this.#waiters.shift();
        if (waiter) waiter.resolve(f);
        else this.#queue.push(f);
      }
    });
    socket.on('error', (e) => this.#fail(e));
    socket.on('close', () => this.#fail(new Error('el pipe se cerró')));
  }

  get alive() {
    return this.#error === null;
  }

  #fail(e) {
    if (this.#error) return;
    this.#error = e;
    for (const w of this.#waiters.splice(0)) w.reject(e);
  }

  send(op, payload) {
    if (this.#error) throw this.#error;
    this.#socket.write(encodeFrame(op, payload));
  }

  nextFrame(timeoutMs) {
    if (this.#queue.length > 0) return Promise.resolve(this.#queue.shift());
    if (this.#error) return Promise.reject(this.#error);
    return new Promise((resolve, reject) => {
      const waiter = {
        resolve: (f) => {
          clearTimeout(timer);
          resolve(f);
        },
        reject: (e) => {
          clearTimeout(timer);
          reject(e);
        },
      };
      const timer = setTimeout(() => {
        const i = this.#waiters.indexOf(waiter);
        if (i >= 0) this.#waiters.splice(i, 1);
        reject(new Error(`sin respuesta en ${timeoutMs} ms`));
      }, timeoutMs);
      this.#waiters.push(waiter);
    });
  }

  close() {
    this.#socket.destroy();
  }
}

function pipePath(prefix, index) {
  return `\\\\?\\pipe\\${prefix}${index}`;
}

function openPipe(path, timeoutMs = 1500) {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ path });
    const timer = setTimeout(() => {
      socket.destroy();
      reject(new Error('timeout al conectar'));
    }, timeoutMs);
    socket.once('connect', () => {
      clearTimeout(timer);
      resolve(socket);
    });
    socket.once('error', (e) => {
      clearTimeout(timer);
      reject(e);
    });
  });
}

/** Prueba discord-ipc-0…9 en orden y se queda con el primero que complete el handshake. */
async function connectDiscord(clientId, prefix) {
  const notes = [];
  for (let i = 0; i <= 9; i++) {
    let socket;
    try {
      socket = await openPipe(pipePath(prefix, i));
    } catch (e) {
      notes.push(`${i}:${e.code ?? e.message}`);
      continue;
    }
    const conn = new IpcConnection(socket);
    try {
      conn.send(OP.HANDSHAKE, { v: 1, client_id: clientId });
      const first = await conn.nextFrame(8000);
      if (first.op === OP.CLOSE) {
        conn.close();
        const err = new Error(`Discord rechazó el handshake en ${prefix}${i}: ${JSON.stringify(first.data)}`);
        err.fatal = true;
        throw err;
      }
      if (first.op === OP.FRAME && first.data?.evt === 'READY') return { conn, index: i, ready: first.data };
      conn.close();
      notes.push(`${i}:respuesta inesperada op=${first.op}`);
    } catch (e) {
      conn.close();
      if (e.fatal) throw e;
      notes.push(`${i}:${e.message}`);
    }
  }
  throw new Error(
    `No hay ningún cliente de Discord escuchando en ${prefix}0…9 ` +
      `(¿está Discord de escritorio abierto y con la sesión iniciada?). Intentos: ${notes.join(', ')}`,
  );
}

async function request(conn, cmd, args, timeoutMs = 15000) {
  const nonce = randomUUID();
  conn.send(OP.FRAME, { cmd, args, nonce });
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const remaining = deadline - Date.now();
    if (remaining <= 0) throw new Error(`sin respuesta a ${cmd} en ${timeoutMs} ms`);
    const f = await conn.nextFrame(remaining);
    if (f.op === OP.CLOSE) {
      const e = new Error(`Discord cerró la conexión: ${JSON.stringify(f.data)}`);
      e.close = f.data;
      throw e;
    }
    if (f.op === OP.FRAME && f.data?.nonce === nonce) return f.data;
    // Otros frames (eventos no solicitados) se ignoran.
  }
}

// ───────────────────────────── Casos de prueba ─────────────────────────────

// Imágenes públicas y neutras (sin marcas) para probar URLs externas. Las descarga el proxy de
// Discord, no esta sonda.
const IMG = Object.freeze({
  png: 'https://upload.wikimedia.org/wikipedia/commons/thumb/4/47/PNG_transparency_demonstration_1.png/330px-PNG_transparency_demonstration_1.png',
  jpg: 'https://upload.wikimedia.org/wikipedia/commons/a/a9/Example.jpg',
  gif: 'https://upload.wikimedia.org/wikipedia/commons/2/2c/Rotating_earth_%28large%29.gif',
  webp: 'https://www.gstatic.com/webp/animated/1.webp',
  avif: 'https://raw.githubusercontent.com/link-u/avif-sample-images/master/fox.profile0.8bpc.yuv420.avif',
});
const LINK = 'https://example.com/presenceforge';
const BASE = Object.freeze({ details: 'Sonda PresenceForge', state: 'Verificando límites' });

const rep = (n, s = 'x') => s.repeat(n);
/** URL https válida de longitud exacta `n` (relleno en la query). */
const urlLen = (base, n) => {
  const k = n - base.length - 3;
  if (k < 0) throw new Error(`URL base demasiado larga para ${n} caracteres`);
  return `${base}?p=${rep(k)}`;
};
const nowSec = () => Math.floor(Date.now() / 1000);
const nowMs = () => Date.now();
const localMidnightMs = () => {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};
const btn = (label, url = LINK) => ({ label, url });

function richActivity() {
  return {
    type: 0,
    details: 'Programando con IA',
    state: 'Construyendo algo grande',
    timestamps: { start: nowMs() - 5 * 60_000 },
    assets: {
      large_image: IMG.png,
      large_text: 'Imagen grande (texto al pasar el ratón)',
      small_image: IMG.jpg,
      small_text: 'Imagen pequeña',
    },
    party: { id: 'pf-probe-party', size: [1, 4] },
    buttons: [btn('Botón uno', 'https://example.com/uno'), btn('Botón dos', 'https://example.com/dos')],
  };
}

function showcaseActivity() {
  const a = richActivity();
  return {
    ...a,
    name: 'PresenceForge',
    status_display_type: 2,
    details_url: 'https://example.com/details',
    state_url: 'https://example.com/state',
    assets: { ...a.assets, large_url: 'https://example.com/large', small_url: 'https://example.com/small' },
  };
}

function buildCases(suite) {
  const V = (id, title, hypothesis, activity) => ({ id, suite: 'validation', title, hypothesis, activity });
  const F = (id, title, hypothesis, activity) => ({
    id,
    suite: 'features',
    title,
    hypothesis,
    activity,
    visual: true,
  });

  const validation = [
    V('V01', 'details · 1 carácter', 'rechazado (mín. 2)', () => ({ ...BASE, details: 'a' })),
    V('V02', 'details · 2 caracteres', 'aceptado', () => ({ ...BASE, details: 'ab' })),
    V('V03', 'details · 128 caracteres', 'aceptado', () => ({ ...BASE, details: rep(128) })),
    V('V04', 'details · 129 caracteres', 'rechazado (máx. 128)', () => ({ ...BASE, details: rep(129) })),
    V('V05', 'details · solo espacios', '¿rechazado tras recortar?', () => ({ ...BASE, details: '   ' })),
    V('V06', 'details · espacios alrededor', '¿eco recortado?', () => ({ ...BASE, details: '  ab  ' })),
    V('V07', 'details · 64 emoji (128 unidades UTF-16)', 'aceptado si cuenta UTF-16 o code points', () => ({
      ...BASE,
      details: rep(64, '😀'),
    })),
    V('V08', 'details · 65 emoji (130 unidades UTF-16)', 'rechazado si cuenta UTF-16', () => ({
      ...BASE,
      details: rep(65, '😀'),
    })),
    V('V09', 'details · 128 «é» (256 bytes UTF-8)', 'aceptado si no cuenta bytes', () => ({
      ...BASE,
      details: rep(128, 'é'),
    })),
    V('V10', 'details · Unicode mixto y RTL', 'aceptado', () => ({ ...BASE, details: 'Hola 👋 مرحبا שלום' })),
    V('V11', 'state · 1 carácter', 'rechazado (mín. 2)', () => ({ ...BASE, state: 'a' })),
    V('V12', 'state · 129 caracteres', 'rechazado (máx. 128)', () => ({ ...BASE, state: rep(129) })),
    V('V13', 'name · 1 carácter', '?', () => ({ ...BASE, name: 'a' })),
    V('V14', 'name · 129 caracteres', '?', () => ({ ...BASE, name: rep(129) })),
    V('V16', 'large_text · 1 carácter', '?', () => ({
      ...BASE,
      assets: { large_image: IMG.png, large_text: 'a' },
    })),
    V('V17', 'large_text · 129 caracteres', 'rechazado (máx. 128)', () => ({
      ...BASE,
      assets: { large_image: IMG.png, large_text: rep(129) },
    })),
    V('V18', 'small_text · 129 caracteres', 'rechazado (máx. 128)', () => ({
      ...BASE,
      assets: { large_image: IMG.png, small_image: IMG.jpg, small_text: rep(129) },
    })),
    V('V19', 'large_image · clave de asset de 257', '?', () => ({
      ...BASE,
      assets: { large_image: rep(257, 'k') },
    })),
    V('V20', 'large_image · URL https de 256', '?', () => ({
      ...BASE,
      assets: { large_image: urlLen(IMG.png, 256) },
    })),
    V('V21', 'large_image · URL https de 257', '?', () => ({
      ...BASE,
      assets: { large_image: urlLen(IMG.png, 257) },
    })),
    V('V22', 'large_image · URL https de 513', '?', () => ({
      ...BASE,
      assets: { large_image: urlLen(IMG.png, 513) },
    })),
    V('V23', 'large_image · URL http (sin TLS)', '?', () => ({
      ...BASE,
      assets: { large_image: IMG.png.replace('https:', 'http:') },
    })),
    V('V24', 'details_url · http', '?', () => ({ ...BASE, details_url: 'http://example.com/' })),
    V('V25', 'details_url · texto que no es URL', 'rechazado', () => ({
      ...BASE,
      details_url: 'esto no es una url',
    })),
    V('V26', 'details_url · 256', '?', () => ({ ...BASE, details_url: urlLen(LINK, 256) })),
    V('V27', 'details_url · 257', '?', () => ({ ...BASE, details_url: urlLen(LINK, 257) })),
    V('V28', 'details_url · 513', '?', () => ({ ...BASE, details_url: urlLen(LINK, 513) })),
    V('V29', 'state_url · 513', '?', () => ({ ...BASE, state_url: urlLen(LINK, 513) })),
    V('V30', 'large_url · http', '?', () => ({
      ...BASE,
      assets: { large_image: IMG.png, large_url: 'http://example.com/' },
    })),
    V('V31', 'large_url · 257', '?', () => ({
      ...BASE,
      assets: { large_image: IMG.png, large_url: urlLen(LINK, 257) },
    })),
    V('V32', 'large_url · 513', '?', () => ({
      ...BASE,
      assets: { large_image: IMG.png, large_url: urlLen(LINK, 513) },
    })),
    V('V33', 'small_url · 513', '?', () => ({
      ...BASE,
      assets: { large_image: IMG.png, small_image: IMG.jpg, small_url: urlLen(LINK, 513) },
    })),
    V('V34', 'botones · 3', 'rechazado (máx. 2)', () => ({
      ...BASE,
      buttons: [btn('Uno'), btn('Dos'), btn('Tres')],
    })),
    V('V35', 'botón · etiqueta vacía', 'rechazado', () => ({ ...BASE, buttons: [btn('')] })),
    V('V36', 'botón · etiqueta de 32', 'aceptado', () => ({ ...BASE, buttons: [btn(rep(32, 'b'))] })),
    V('V37', 'botón · etiqueta de 33', 'rechazado (máx. 32)', () => ({
      ...BASE,
      buttons: [btn(rep(33, 'b'))],
    })),
    V('V38', 'botón · URL de 512', 'aceptado', () => ({
      ...BASE,
      buttons: [btn('Enlace', urlLen(LINK, 512))],
    })),
    V('V39', 'botón · URL de 513', 'rechazado (máx. 512)', () => ({
      ...BASE,
      buttons: [btn('Enlace', urlLen(LINK, 513))],
    })),
    V('V40', 'botón · URL http', '?', () => ({ ...BASE, buttons: [btn('Enlace', 'http://example.com/')] })),
    V('V41', 'botón · URL sin esquema', 'rechazado', () => ({
      ...BASE,
      buttons: [btn('Enlace', 'example.com')],
    })),
    V('V42', 'party · tamaño [2, 1] (actual > máx.)', '?', () => ({
      ...BASE,
      party: { id: 'pf-probe', size: [2, 1] },
    })),
    V('V43', 'party · tamaño [0, 5]', '?', () => ({ ...BASE, party: { id: 'pf-probe', size: [0, 5] } })),
    V('V44', 'party · tamaño [1, 0]', '?', () => ({ ...BASE, party: { id: 'pf-probe', size: [1, 0] } })),
    V('V45', 'party · id de 129', '?', () => ({ ...BASE, party: { id: rep(129, 'p'), size: [1, 2] } })),
    V('V46', 'party · tamaño sin id', '?', () => ({ ...BASE, party: { size: [1, 4] } })),
    V('V53', 'timestamps.start en segundos', 'aceptado; ¿eco normalizado a ms?', () => ({
      ...BASE,
      timestamps: { start: nowSec() },
    })),
    V('V54', 'timestamps.start en milisegundos', 'aceptado', () => ({
      ...BASE,
      timestamps: { start: nowMs() },
    })),
    V('V55', 'timestamps · end anterior a start', '?', () => ({
      ...BASE,
      timestamps: { start: nowMs(), end: nowMs() - 60_000 },
    })),
    V('V60', 'large_image · URL https de 300', 'aceptado (SDK: 1–300)', () => ({
      ...BASE,
      assets: { large_image: urlLen(IMG.png, 300) },
    })),
    V('V61', 'large_image · URL https de 301', 'rechazado (SDK: 1–300)', () => ({
      ...BASE,
      assets: { large_image: urlLen(IMG.png, 301) },
    })),
    V('V62', 'party · id de 1 carácter', '¿rechazado? (SDK: 2–128)', () => ({
      ...BASE,
      party: { id: 'p', size: [1, 2] },
    })),
    V('V63', 'large_text sin large_image', '¿ignorado o rechazado?', () => ({
      ...BASE,
      assets: { large_text: 'Texto sin imagen' },
    })),
    V('V64', 'buttons · array vacío', '¿falla la llamada?', () => ({ ...BASE, buttons: [] })),
    V('V58', 'activity: null (limpiar)', 'aceptado', () => null),
    {
      id: 'V59',
      suite: 'validation',
      title: 'activity omitida (limpiar)',
      hypothesis: 'aceptado',
      omitActivity: true,
    },
  ];

  const features = [
    F('F01', 'Jugando · completa, sin name', 'aceptado; encabezado = nombre de la app', richActivity),
    F('F02', 'Jugando · name personalizado', '¿«Jugando a Sonda PresenceForge»?', () => ({
      ...richActivity(),
      name: 'Sonda PresenceForge',
    })),
    F('F03', 'status_display_type 0 (Name)', 'lista de miembros: name', () => ({
      ...richActivity(),
      name: 'Sonda PresenceForge',
      status_display_type: 0,
    })),
    F('F04', 'status_display_type 1 (State)', 'lista de miembros: state', () => ({
      ...richActivity(),
      name: 'Sonda PresenceForge',
      status_display_type: 1,
    })),
    F('F05', 'status_display_type 2 (Details)', 'lista de miembros: details', () => ({
      ...richActivity(),
      name: 'Sonda PresenceForge',
      status_display_type: 2,
    })),
    F('F06', 'URLs clicables (details/state/large/small)', 'texto e imágenes clicables (para otros)', () => {
      const a = richActivity();
      return {
        ...a,
        details_url: 'https://example.com/details',
        state_url: 'https://example.com/state',
        assets: {
          ...a.assets,
          large_url: 'https://example.com/large',
          small_url: 'https://example.com/small',
        },
      };
    }),
    F('F07', 'Escuchando (2) con inicio y fin', '¿barra de progreso?', () => ({
      ...richActivity(),
      type: 2,
      timestamps: { start: nowMs() - 60_000, end: nowMs() + 180_000 },
    })),
    F('F08', 'Viendo (3) con inicio y fin', '¿barra de progreso?', () => ({
      ...richActivity(),
      type: 3,
      timestamps: { start: nowMs() - 600_000, end: nowMs() + 1_800_000 },
    })),
    F('F09', 'Compitiendo (5)', '«Compitiendo en …»', () => ({ ...richActivity(), type: 5 })),
    F('F10', 'Imagen GIF animada por URL', '¿se anima?', () => ({
      ...richActivity(),
      assets: { large_image: IMG.gif, large_text: 'GIF animado' },
    })),
    F('F11', 'Imagen WebP animada por URL', '¿se ve / se anima?', () => ({
      ...richActivity(),
      assets: { large_image: IMG.webp, large_text: 'WebP animado' },
    })),
    F('F12', 'Imagen AVIF por URL', '¿se ve?', () => ({
      ...richActivity(),
      assets: { large_image: IMG.avif, large_text: 'AVIF' },
    })),
    F('F13', 'Cuenta atrás (solo end)', '«mm:ss restantes»', () => ({
      ...richActivity(),
      timestamps: { end: nowMs() + 10 * 60_000 },
    })),
    F('F14', 'Hora local (start = medianoche)', 'el contador muestra la hora local', () => ({
      ...richActivity(),
      timestamps: { start: localMidnightMs() },
    })),
    F('F15', 'Limpiar (activity null)', 'la presencia desaparece', () => null),
  ];

  const ratelimit = Array.from({ length: 8 }, (_, i) => ({
    id: `R0${i + 1}`,
    suite: 'ratelimit',
    title: `ráfaga ${i + 1}/8 (1 por segundo)`,
    hypothesis: '¿error, cierre o cola silenciosa?',
    activity: () => ({
      ...BASE,
      details: `Ráfaga ${i + 1}/8`,
      state: new Date().toISOString().slice(11, 19),
    }),
    delayAfter: 1,
  }));
  ratelimit.push({
    id: 'R09',
    suite: 'ratelimit',
    title: 'tras 25 s de pausa',
    hypothesis: 'aceptado',
    activity: () => ({ ...BASE, details: 'Tras la pausa' }),
    delayBefore: 25,
  });

  switch (suite) {
    case 'validation':
      return validation;
    case 'features':
      return features;
    case 'all':
      return [...validation, ...features];
    case 'ratelimit':
      return ratelimit;
    case 'clear':
      return [V('C01', 'limpiar (activity null)', 'aceptado', () => null)];
    default:
      return [];
  }
}

// ───────────────────────────── Ejecución ─────────────────────────────

const truncate = (s, n) => {
  const t = String(s ?? '');
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
};

function summarizeEcho(e) {
  if (e === null || e === undefined) return 'eco: null';
  const parts = [];
  if ('name' in e) parts.push(`name=${JSON.stringify(e.name)}`);
  if ('type' in e) parts.push(`type=${e.type}`);
  if ('status_display_type' in e) parts.push(`sdt=${e.status_display_type}`);
  if (e.assets?.large_image) parts.push(`large_image=${truncate(e.assets.large_image, 48)}`);
  if (e.timestamps) parts.push(`timestamps=${JSON.stringify(e.timestamps)}`);
  if (e.details_url || e.state_url || e.assets?.large_url || e.assets?.small_url) parts.push('urls✓');
  if (Array.isArray(e.buttons)) parts.push(`buttons=${JSON.stringify(e.buttons)}`);
  return parts.join(' ') || 'eco sin campos destacados';
}

function formatLine(c, o) {
  const tag = { accepted: 'ACEPTADO ', rejected: 'RECHAZADO', failed: 'FALLO    ' }[o.result];
  const detail =
    o.result === 'accepted'
      ? summarizeEcho(o.echo)
      : o.result === 'rejected'
        ? `${o.code}: ${o.message}`
        : o.message;
  return `[${c.id}] ${tag} ${c.title} — ${truncate(detail, 240)}`;
}

function redactReady(ready) {
  const data = ready?.data ?? {};
  return {
    cmd: ready?.cmd ?? null,
    evt: ready?.evt ?? null,
    v: data.v ?? null,
    config: data.config ?? null,
    user: data.user ? '[redactado]' : null,
    userFieldNames: data.user ? Object.keys(data.user).sort() : [],
  };
}

async function askEnter(message) {
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  try {
    await rl.question(message);
  } finally {
    rl.close();
  }
}

async function runCases(session, cases, opts, log) {
  const results = [];
  for (const c of cases) {
    if (interrupted) break;
    if (c.delayBefore) await sleep(c.delayBefore * 1000);
    const activity = c.omitActivity ? undefined : c.activity();
    const args = c.omitActivity ? { pid: process.pid } : { pid: process.pid, activity };
    const at = new Date().toISOString();
    let outcome;
    try {
      if (!session.conn.alive) await session.reconnect();
      const resp = await request(session.conn, 'SET_ACTIVITY', args);
      outcome =
        resp.evt === 'ERROR'
          ? { result: 'rejected', code: resp.data?.code ?? null, message: resp.data?.message ?? null }
          : { result: 'accepted', echo: resp.data ?? null };
    } catch (e) {
      outcome = { result: 'failed', message: e.message, close: e.close ?? null };
    }
    results.push({
      id: c.id,
      suite: c.suite,
      title: c.title,
      hypothesis: c.hypothesis,
      sent: c.omitActivity ? '(omitida)' : activity,
      at,
      ...outcome,
    });
    log(formatLine(c, outcome));
    if (outcome.result === 'accepted' && opts.interactive && c.visual) {
      const sentAt = Date.now();
      await askEnter('   ↳ Mira tu perfil y la lista de miembros en Discord; pulsa Enter para seguir… ');
      // El modo interactivo respeta igualmente la separación mínima entre cambios.
      const remaining = opts.delay * 1000 - (Date.now() - sentAt);
      if (remaining > 0) {
        log(`   (esperando ${Math.ceil(remaining / 1000)} s para respetar el ritmo mínimo…)`);
        await sleep(remaining);
      }
    } else {
      const wait = c.delayAfter ?? (outcome.result === 'accepted' ? opts.delay : opts.rejectDelay);
      if (wait > 0) await sleep(wait * 1000);
    }
  }
  return results;
}

async function clearPresence(session) {
  try {
    if (!session.conn.alive) return;
    const r = await request(session.conn, 'SET_ACTIVITY', { pid: process.pid, activity: null }, 5000);
    if (r.evt === 'ERROR') await request(session.conn, 'SET_ACTIVITY', { pid: process.pid }, 5000);
  } catch {
    // Si falla, Discord limpia igualmente la presencia al terminar este proceso (pid).
  }
}

async function openSession(clientId, prefix, log) {
  const first = await connectDiscord(clientId, prefix);
  const session = {
    conn: first.conn,
    index: first.index,
    ready: first.ready,
    async reconnect() {
      log('   (reconectando…)');
      const next = await connectDiscord(clientId, prefix);
      session.conn = next.conn;
      session.index = next.index;
    },
  };
  return session;
}

function timestampSlug(d = new Date()) {
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
}

// ───────────────────────────── Autotest (servidor simulado) ─────────────────────────────

function mockValidate(a) {
  const len = (s) => String(s).length;
  for (const k of ['details', 'state', 'name']) {
    if (a[k] != null && (typeof a[k] !== 'string' || len(a[k]) < 2 || len(a[k]) > 128))
      return `"${k}" inválido`;
  }
  for (const k of ['large_text', 'small_text']) {
    const v = a.assets?.[k];
    if (v != null && (len(v) < 2 || len(v) > 128)) return `"${k}" inválido`;
  }
  if (
    a.buttons &&
    (a.buttons.length > 2 ||
      a.buttons.some((b) => !b.label || len(b.label) > 32 || !/^https?:\/\//.test(b.url) || len(b.url) > 512))
  ) {
    return '"buttons" inválido';
  }
  if (a.type != null && ![0, 2, 3, 5].includes(a.type)) return '"type" inválido';
  if (a.status_display_type != null && ![0, 1, 2].includes(a.status_display_type))
    return '"status_display_type" inválido';
  return null;
}

async function startMockDiscord(prefix) {
  const state = { handshakes: 0, setActivity: 0, pongReceived: false };
  const server = net.createServer((socket) => {
    const reader = new FrameReader();
    let ready = false;
    socket.on('error', () => {});
    socket.on('data', (chunk) => {
      let frames;
      try {
        frames = reader.push(chunk);
      } catch {
        socket.destroy();
        return;
      }
      for (const f of frames) {
        if (!ready) {
          const valid =
            f.op === OP.HANDSHAKE && f.data?.v === 1 && /^\d{17,20}$/.test(String(f.data?.client_id ?? ''));
          if (!valid) {
            socket.end(encodeFrame(OP.CLOSE, { code: 4000, message: 'Invalid Client ID' }));
            return;
          }
          ready = true;
          state.handshakes++;
          socket.write(
            encodeFrame(OP.FRAME, {
              cmd: 'DISPATCH',
              evt: 'READY',
              nonce: null,
              data: {
                v: 1,
                config: { cdn_host: 'cdn.invalid', api_endpoint: '//api.invalid', environment: 'mock' },
                user: { id: '0', username: 'mock-user', global_name: 'Mock', avatar: null },
              },
            }),
          );
          socket.write(encodeFrame(OP.PING, { mock: true }));
          continue;
        }
        if (f.op === OP.PONG) {
          state.pongReceived = true;
          continue;
        }
        if (f.op === OP.FRAME && f.data?.cmd === 'SET_ACTIVITY') {
          state.setActivity++;
          const act = f.data.args?.activity;
          const problem = act == null ? null : mockValidate(act);
          const resp = problem
            ? {
                cmd: 'SET_ACTIVITY',
                evt: 'ERROR',
                nonce: f.data.nonce,
                data: { code: 4000, message: problem },
              }
            : {
                cmd: 'SET_ACTIVITY',
                evt: null,
                nonce: f.data.nonce,
                data:
                  act == null
                    ? null
                    : { ...act, name: act.name ?? 'Mock App', application_id: '0', type: act.type ?? 0 },
              };
          socket.write(encodeFrame(OP.FRAME, resp));
        }
      }
    });
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(pipePath(prefix, 0), resolve);
  });
  return { server, state };
}

async function selfTest() {
  const prefix = `pf-probe-selftest-${process.pid}-`;
  const { server, state } = await startMockDiscord(prefix);
  const check = (cond, msg) => {
    if (!cond) throw new Error(`Autotest falló: ${msg}`);
  };
  try {
    // 1) Handshake con un ID inválido → el servidor cierra con 4000 y la sonda lo reporta como fatal.
    let rejectedOk = false;
    try {
      await connectDiscord('123', prefix);
    } catch (e) {
      rejectedOk = /4000/.test(e.message);
    }
    check(rejectedOk, 'el handshake inválido no se reportó con el código 4000');

    // 2) Ciclo completo de todas las suites sin esperas.
    const session = await openSession('123456789012345678', prefix, () => {});
    const cases = [
      ...buildCases('all'),
      ...buildCases('ratelimit').map((c) => ({ ...c, delayBefore: 0, delayAfter: 0 })),
    ];
    const results = await runCases(
      session,
      cases,
      { delay: 0, rejectDelay: 0, interactive: false },
      () => {},
    );
    await clearPresence(session);
    session.conn.close();

    check(results.length === cases.length, `se esperaban ${cases.length} resultados y hay ${results.length}`);
    check(
      results.every((r) => r.result !== 'failed'),
      'algún caso falló a nivel de transporte',
    );
    check(
      results.some((r) => r.result === 'accepted'),
      'ningún caso aceptado',
    );
    check(
      results.some((r) => r.result === 'rejected'),
      'ningún caso rechazado',
    );
    check(state.pongReceived, 'el PING del servidor no recibió PONG');
    check(redactReady(session.ready).user === '[redactado]', 'el usuario del READY no se redactó');
    const ids = new Set(cases.map((c) => c.id));
    check(ids.size === cases.length, 'hay IDs de caso duplicados');

    console.log(
      `Autotest OK · ${results.length} casos (${results.filter((r) => r.result === 'accepted').length} aceptados, ` +
        `${results.filter((r) => r.result === 'rejected').length} rechazados) · handshakes=${state.handshakes} · PONG✓`,
    );
  } finally {
    server.close();
  }
}

// ───────────────────────────── CLI ─────────────────────────────

const HELP = `
PresenceForge · sonda IPC de Discord (solo SET_ACTIVITY por el pipe local oficial)

  node tools/discord-probe/probe.mjs --client-id <APPLICATION_ID> [opciones]

Opciones:
  --suite <s>         validation | features | all (por defecto) | showcase | ratelimit | clear
                        validation  límites y formatos (≈ 14 min a 15 s por caso)
                        features    casos visibles: name, status_display_type, URLs, tipos, imágenes
                        showcase    fija una presencia completa durante --hold segundos y la limpia
                        ratelimit   OPCIONAL: 8 cambios en 8 s para ver cómo responde Discord
                        clear       limpia la presencia y sale
  --only <ids>        ejecuta solo esos casos (p. ej. --only V01,F02)
  --interactive       pausa tras cada caso visible para que mires tu perfil en Discord
  --delay <s>         espera mínima tras un cambio aceptado (por defecto 15, la pauta oficial más prudente)
  --reject-delay <s>  espera tras un caso rechazado (por defecto 15)
  --hold <s>          duración de showcase (por defecto 120)
  --out <archivo>     informe JSON (por defecto tools/discord-probe/results/probe-AAAAMMDD-HHMMSS.json)
  --pipe-prefix <p>   prefijo del pipe (por defecto discord-ipc-; solo para pruebas)
  --self-test         prueba la sonda contra un servidor simulado (no toca Discord)
`;

function parseArgs(args) {
  const opts = {
    clientId: null,
    suite: 'all',
    only: null,
    interactive: false,
    delay: 15,
    rejectDelay: 15,
    hold: 120,
    out: null,
    pipePrefix: 'discord-ipc-',
    selfTest: false,
    help: false,
  };
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    const next = () => {
      const v = args[++i];
      if (v === undefined) throw new Error(`Falta el valor de ${a}`);
      return v;
    };
    switch (a) {
      case '--client-id':
        opts.clientId = next();
        break;
      case '--suite':
        opts.suite = next();
        break;
      case '--only':
        opts.only = next()
          .split(',')
          .map((s) => s.trim().toUpperCase())
          .filter(Boolean);
        break;
      case '--interactive':
        opts.interactive = true;
        break;
      case '--delay':
        opts.delay = Number(next());
        break;
      case '--reject-delay':
        opts.rejectDelay = Number(next());
        break;
      case '--hold':
        opts.hold = Number(next());
        break;
      case '--out':
        opts.out = next();
        break;
      case '--pipe-prefix':
        opts.pipePrefix = next();
        break;
      case '--self-test':
        opts.selfTest = true;
        break;
      case '-h':
      case '--help':
        opts.help = true;
        break;
      default:
        throw new Error(`Opción desconocida: ${a}`);
    }
  }
  return opts;
}

function validateOpts(o) {
  if (!/^\d{17,20}$/.test(o.clientId ?? ''))
    throw new Error('--client-id debe ser un Application ID numérico (17–20 dígitos)');
  if (!SUITES.includes(o.suite)) throw new Error(`--suite debe ser una de: ${SUITES.join(', ')}`);
  for (const k of ['delay', 'rejectDelay', 'hold']) {
    if (!Number.isFinite(o[k]) || o[k] < 0) throw new Error(`--${k} debe ser un número ≥ 0`);
  }
  if (!/^[A-Za-z0-9._-]{1,64}$/.test(o.pipePrefix)) throw new Error('--pipe-prefix no válido');
}

async function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
    if (opts.help) {
      console.log(HELP);
      return;
    }
    if (opts.selfTest) {
      await selfTest();
      return;
    }
    validateOpts(opts);
  } catch (e) {
    console.error(`Error: ${e.message}`);
    console.log(HELP);
    process.exitCode = 2;
    return;
  }

  process.on('SIGINT', () => {
    if (interrupted) process.exit(130);
    interrupted = true;
    console.log('\nInterrumpido: limpiando la presencia antes de salir… (Ctrl+C otra vez para forzar)');
  });

  const log = (line) => console.log(line);
  const startedAt = new Date();
  const session = await openSession(opts.clientId, opts.pipePrefix, log);
  log(
    `Conectado a ${opts.pipePrefix}${session.index} · READY v${session.ready?.data?.v ?? '?'} (datos del usuario redactados)`,
  );

  let results = [];
  try {
    if (opts.suite === 'showcase') {
      const resp = await request(session.conn, 'SET_ACTIVITY', {
        pid: process.pid,
        activity: showcaseActivity(),
      });
      const outcome =
        resp.evt === 'ERROR'
          ? { result: 'rejected', code: resp.data?.code ?? null, message: resp.data?.message ?? null }
          : { result: 'accepted', echo: resp.data ?? null };
      results.push({
        id: 'S01',
        suite: 'showcase',
        title: 'presencia de exhibición',
        sent: showcaseActivity(),
        at: new Date().toISOString(),
        ...outcome,
      });
      log(formatLine({ id: 'S01', title: 'presencia de exhibición' }, outcome));
      if (outcome.result === 'accepted') {
        log(
          `Manteniendo la presencia ${opts.hold} s. Pide a alguien que la mire desde otra cuenta (los botones solo los ven los demás).`,
        );
        for (let left = opts.hold; left > 0 && !interrupted; left -= 1) await sleep(1000);
      }
    } else {
      let cases = buildCases(opts.suite);
      if (opts.only)
        cases = [...buildCases('all'), ...buildCases('ratelimit')].filter((c) => opts.only.includes(c.id));
      if (cases.length === 0) throw new Error('No hay casos que ejecutar (revisa --suite/--only)');
      log(`Ejecutando ${cases.length} casos (suite: ${opts.only ? 'only' : opts.suite})…`);
      results = await runCases(session, cases, opts, log);
    }
  } finally {
    await clearPresence(session);
    session.conn.close();
  }

  const report = {
    tool: 'presenceforge-discord-probe',
    probeVersion: PROBE_VERSION,
    startedAt: startedAt.toISOString(),
    finishedAt: new Date().toISOString(),
    node: process.version,
    platform: `${process.platform}-${process.arch}`,
    suite: opts.only ? `only:${opts.only.join(',')}` : opts.suite,
    pipe: `${opts.pipePrefix}${session.index}`,
    ready: redactReady(session.ready),
    cases: results,
  };
  const out = opts.out
    ? resolvePath(opts.out)
    : join(HERE, 'results', `probe-${timestampSlug(startedAt)}.json`);
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, `${JSON.stringify(report, null, 2)}\n`, 'utf8');

  const count = (r) => results.filter((x) => x.result === r).length;
  log('');
  log(
    `Resumen: ${results.length} casos · ${count('accepted')} aceptados · ${count('rejected')} rechazados · ${count('failed')} fallos`,
  );
  log(`Informe: ${out}`);
}

main().catch((e) => {
  console.error(`Error: ${e.message}`);
  process.exitCode = 1;
});
