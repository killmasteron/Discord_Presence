// Discord simulado sobre un named pipe propio (nunca `discord-ipc-N`).
//
// Habla el mismo protocolo que el servidor de `crates/presenceforge-core/tests/support`:
// frames con cabecera de 8 bytes (opcode u32 LE + longitud u32 LE) y JSON. Responde
// READY al handshake y confirma cada SET_ACTIVITY devolviendo la actividad. Registra
// todo lo recibido para que la E2E compruebe qué envió la app.

import net from 'node:net';

const OP = { handshake: 0, frame: 1, close: 2, ping: 3, pong: 4 };

/** @param {number} op @param {unknown} body */
function encode(op, body) {
  const json = Buffer.from(JSON.stringify(body), 'utf8');
  const head = Buffer.alloc(8);
  head.writeUInt32LE(op, 0);
  head.writeUInt32LE(json.length, 4);
  return Buffer.concat([head, json]);
}

/**
 * Arranca el servidor en `${prefix}0`.
 * @param {string} prefix Prefijo completo, p. ej. `\\.\pipe\pf-e2e-1234-`.
 */
export async function startMockDiscord(prefix) {
  /** @type {{at: number, op: number, body: any}[]} */
  const received = [];
  /** @type {Set<net.Socket>} */
  const sockets = new Set();
  let connections = 0;

  const server = net.createServer((socket) => {
    connections++;
    sockets.add(socket);
    let buffer = Buffer.alloc(0);
    socket.on('close', () => sockets.delete(socket));
    socket.on('error', () => sockets.delete(socket));
    socket.on('data', (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      while (buffer.length >= 8) {
        const op = buffer.readUInt32LE(0);
        const len = buffer.readUInt32LE(4);
        if (buffer.length < 8 + len) break;
        const raw = buffer.subarray(8, 8 + len).toString('utf8');
        buffer = buffer.subarray(8 + len);
        let body;
        try {
          body = JSON.parse(raw);
        } catch {
          body = { unparsable: raw };
        }
        received.push({ at: Date.now(), op, body });
        reply(socket, op, body);
      }
    });
  });

  /** @param {net.Socket} socket @param {number} op @param {any} body */
  function reply(socket, op, body) {
    if (op === OP.handshake) {
      socket.write(
        encode(OP.frame, {
          cmd: 'DISPATCH',
          evt: 'READY',
          data: {
            v: 1,
            config: { cdn_host: 'cdn.example.invalid' },
            user: { id: '1', username: 'simulado', global_name: null, avatar: null },
          },
          nonce: null,
        }),
      );
    } else if (op === OP.frame && body?.cmd === 'SET_ACTIVITY') {
      socket.write(
        encode(OP.frame, {
          cmd: 'SET_ACTIVITY',
          data: body.args?.activity ?? null,
          evt: null,
          nonce: body.nonce,
        }),
      );
    } else if (op === OP.ping) {
      socket.write(encode(OP.pong, body));
    } else if (op === OP.close) {
      socket.end();
    }
  }

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(`${prefix}0`, () => resolve(undefined));
  });

  return {
    received,
    get connections() {
      return connections;
    },
    /** Frames SET_ACTIVITY recibidos. */
    activities() {
      return received.filter((r) => r.op === OP.frame && r.body?.cmd === 'SET_ACTIVITY');
    },
    /** Todo lo que no sea handshake, SET_ACTIVITY, ping o cierre (debe quedar vacío). */
    unexpected() {
      return received.filter(
        (r) =>
          !(r.op === OP.handshake || r.op === OP.ping || r.op === OP.close) &&
          !(r.op === OP.frame && r.body?.cmd === 'SET_ACTIVITY'),
      );
    },
    handshakes() {
      return received.filter((r) => r.op === OP.handshake).map((r) => r.body);
    },
    async close() {
      for (const s of sockets) s.destroy();
      await new Promise((resolve) => server.close(() => resolve(undefined)));
    },
  };
}
