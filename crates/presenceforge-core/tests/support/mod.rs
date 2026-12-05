//! Discord simulado y programable para las pruebas del cliente.
//!
//! El servidor habla el protocolo IPC con su **propio** lector de frames (no reutiliza el
//! decodificador del núcleo, para no compartir errores con el código probado). Registra
//! todo lo que recibe con su instante (`tokio::time::Instant`, así que vale tanto con el
//! reloj real como con el reloj pausado) y responde según un guion:
//!
//! - handshake: `READY` (por defecto), `ERROR`, `CLOSE` o silencio;
//! - `SET_ACTIVITY`: acuse con eco (por defecto), `ERROR`, `CLOSE`, silencio o bytes
//!   arbitrarios;
//! - órdenes de la prueba: `CLOSE`, corte brusco, `PING` o bytes crudos.
//!
//! Dos frentes: [`MemoryConnector`] (flujos en memoria, con huecos configurables por
//! índice: inexistente, ocupado, mudo o servidor) y, en Windows, pipes con nombre reales
//! con un prefijo único por prueba ([`spawn_pipe`], [`busy_pipe`]). Nunca se toca el
//! Discord real del equipo.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::missing_panics_doc
)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use presenceforge_core::discord::{Connector, OpenError};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

/// Application ID ficticio (nunca uno real).
pub const TEST_ID: &str = "1234567890123456789";
/// Segundo Application ID ficticio.
pub const OTHER_ID: &str = "9876543210987654321";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// Respuesta al handshake.
#[derive(Debug, Clone)]
pub enum HandshakeReply {
    /// `DISPATCH`/`READY`.
    Ready,
    /// `ERROR` con código y mensaje (la conexión sigue abierta).
    Error(i64, String),
    /// `CLOSE` con código y mensaje, y corte.
    Close(i64, String),
    /// No responde.
    Silent,
    /// Escribe antes estos bytes (p. ej. un `PING`) y luego responde con la otra.
    Prefixed(Vec<u8>, Box<HandshakeReply>),
}

/// Respuesta a un `SET_ACTIVITY`.
#[derive(Debug, Clone)]
pub enum Reply {
    /// Acuse con eco de la actividad.
    Ack,
    /// `ERROR` con código y mensaje.
    Error(i64, String),
    /// `CLOSE` con código y mensaje, y corte.
    Close(i64, String),
    /// No responde.
    Silent,
    /// Escribe estos bytes tal cual (frames basura, truncados, enormes…).
    Raw(Vec<u8>),
}

/// Orden de la prueba a las conexiones vivas.
#[derive(Debug, Clone)]
pub enum Control {
    /// Envía `CLOSE` y corta.
    Close(i64, String),
    /// Corta sin avisar (Discord se cierra).
    Drop,
    /// Envía un `PING` con ese cuerpo.
    Ping(Vec<u8>),
    /// Escribe bytes crudos.
    Raw(Vec<u8>),
}

/// Lo que ve el servidor.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Se abrió una conexión.
    Connected,
    /// Handshake recibido (JSON).
    Handshake(Value),
    /// `SET_ACTIVITY` recibido.
    SetActivity {
        /// `args.pid`.
        pid: Value,
        /// `nonce`.
        nonce: String,
        /// `args.activity` (`null` = limpiar).
        activity: Value,
    },
    /// `PONG` recibido.
    Pong(Vec<u8>),
    /// Cualquier otro frame (no debería ocurrir nunca).
    Other(u32, Vec<u8>),
    /// La conexión terminó.
    Disconnected,
}

/// Evento con su instante y su conexión.
#[derive(Debug, Clone)]
pub struct Logged {
    /// Instante de recepción.
    pub at: Instant,
    /// Número de conexión (desde 1).
    pub conn: u64,
    /// Evento.
    pub event: Event,
}

#[derive(Debug)]
struct State {
    handshake_default: HandshakeReply,
    handshake_queue: VecDeque<HandshakeReply>,
    set_default: Reply,
    set_queue: VecDeque<Reply>,
    events: Vec<Logged>,
    conns: Vec<(u64, mpsc::UnboundedSender<Control>)>,
    next_conn: u64,
}

#[derive(Debug)]
struct Inner {
    state: Mutex<State>,
    changed: Notify,
}

/// Servidor simulado (clonable; los clones comparten estado).
#[derive(Debug, Clone)]
pub struct MockDiscord {
    inner: Arc<Inner>,
}

impl Default for MockDiscord {
    fn default() -> Self {
        Self::new()
    }
}

impl MockDiscord {
    /// Servidor que acepta el handshake y acusa todo.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    handshake_default: HandshakeReply::Ready,
                    handshake_queue: VecDeque::new(),
                    set_default: Reply::Ack,
                    set_queue: VecDeque::new(),
                    events: Vec::new(),
                    conns: Vec::new(),
                    next_conn: 0,
                }),
                changed: Notify::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Respuesta por defecto al handshake.
    pub fn set_handshake_default(&self, reply: HandshakeReply) {
        self.lock().handshake_default = reply;
    }

    /// Respuesta al siguiente handshake (antes que la de por defecto).
    pub fn push_handshake(&self, reply: HandshakeReply) {
        self.lock().handshake_queue.push_back(reply);
    }

    /// Respuesta por defecto a `SET_ACTIVITY`.
    pub fn set_reply_default(&self, reply: Reply) {
        self.lock().set_default = reply;
    }

    /// Respuesta al siguiente `SET_ACTIVITY` (antes que la de por defecto).
    pub fn push_reply(&self, reply: Reply) {
        self.lock().set_queue.push_back(reply);
    }

    /// Manda una orden a todas las conexiones vivas.
    pub fn control(&self, control: &Control) {
        for (_, tx) in &self.lock().conns {
            let _ = tx.send(control.clone());
        }
    }

    /// Conexiones vivas.
    pub fn live_connections(&self) -> usize {
        self.lock().conns.len()
    }

    /// Copia del registro.
    pub fn events(&self) -> Vec<Logged> {
        self.lock().events.clone()
    }

    /// Los `SET_ACTIVITY` recibidos: `(instante, conexión, actividad)`.
    pub fn sets(&self) -> Vec<(Instant, u64, Value)> {
        self.events()
            .into_iter()
            .filter_map(|l| match l.event {
                Event::SetActivity { activity, .. } => Some((l.at, l.conn, activity)),
                _ => None,
            })
            .collect()
    }

    /// Los handshakes recibidos: `(instante, JSON)`.
    pub fn handshakes(&self) -> Vec<(Instant, Value)> {
        self.events()
            .into_iter()
            .filter_map(|l| match l.event {
                Event::Handshake(v) => Some((l.at, v)),
                _ => None,
            })
            .collect()
    }

    /// Espera a que el registro cumpla `cond`; falla la prueba si no ocurre en `limit`.
    pub async fn wait_until(&self, limit: Duration, what: &str, cond: impl Fn(&[Logged]) -> bool) {
        let result = tokio::time::timeout(limit, async {
            loop {
                let notified = self.inner.changed.notified();
                if cond(&self.lock().events) {
                    return;
                }
                notified.await;
            }
        })
        .await;
        assert!(
            result.is_ok(),
            "no ocurrió «{what}» en {limit:?}; registro: {:#?}",
            self.events()
        );
    }

    /// Espera hasta tener al menos `n` `SET_ACTIVITY`.
    pub async fn wait_sets(&self, n: usize, limit: Duration) {
        self.wait_until(limit, &format!("{n} SET_ACTIVITY"), |e| {
            e.iter()
                .filter(|l| matches!(l.event, Event::SetActivity { .. }))
                .count()
                >= n
        })
        .await;
    }

    fn log(&self, conn: u64, event: Event) {
        self.lock().events.push(Logged {
            at: Instant::now(),
            conn,
            event,
        });
        self.inner.changed.notify_waiters();
    }

    /// Atiende una conexión hasta que se corte.
    pub async fn serve<S>(&self, stream: S)
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (tx, mut controls) = mpsc::unbounded_channel();
        let conn = {
            let mut state = self.lock();
            state.next_conn += 1;
            let id = state.next_conn;
            state.conns.push((id, tx));
            id
        };
        self.log(conn, Event::Connected);

        let (mut reader, mut writer) = tokio::io::split(stream);
        let (frames_tx, mut frames) = mpsc::unbounded_channel();
        let reader_task = tokio::spawn(async move {
            while let Some(frame) = read_frame(&mut reader).await {
                if frames_tx.send(frame).is_err() {
                    break;
                }
            }
        });

        loop {
            tokio::select! {
                frame = frames.recv() => {
                    let Some((opcode, payload)) = frame else { break };
                    if !self.on_frame(conn, &mut writer, opcode, payload).await {
                        break;
                    }
                }
                control = controls.recv() => {
                    let Some(control) = control else { break };
                    let keep = match control {
                        Control::Close(code, message) => {
                            let _ = write_close(&mut writer, code, &message).await;
                            false
                        }
                        Control::Drop => false,
                        Control::Ping(body) => write_frame(&mut writer, OP_PING, &body).await.is_ok(),
                        Control::Raw(bytes) => write_raw(&mut writer, &bytes).await.is_ok(),
                    };
                    if !keep {
                        break;
                    }
                }
            }
        }
        reader_task.abort();
        let _ = writer.shutdown().await;
        drop(writer);
        self.lock().conns.retain(|(id, _)| *id != conn);
        self.log(conn, Event::Disconnected);
    }

    /// Procesa un frame del cliente; `false` = cortar la conexión.
    async fn on_frame<W: AsyncWrite + Unpin>(
        &self,
        conn: u64,
        w: &mut W,
        opcode: u32,
        payload: Vec<u8>,
    ) -> bool {
        match opcode {
            OP_HANDSHAKE => {
                let value: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
                self.log(conn, Event::Handshake(value));
                let mut reply = {
                    let mut s = self.lock();
                    s.handshake_queue
                        .pop_front()
                        .unwrap_or_else(|| s.handshake_default.clone())
                };
                while let HandshakeReply::Prefixed(bytes, inner) = reply {
                    if write_raw(w, &bytes).await.is_err() {
                        return false;
                    }
                    reply = *inner;
                }
                match reply {
                    HandshakeReply::Ready => {
                        let ready = json!({
                            "cmd": "DISPATCH",
                            "evt": "READY",
                            "data": {
                                "v": 1,
                                "config": {"cdn_host": "cdn.example.invalid"},
                                "user": {"id": "1", "username": "simulado", "global_name": null, "avatar": null}
                            },
                            "nonce": null
                        });
                        write_json(w, OP_FRAME, &ready).await.is_ok()
                    }
                    HandshakeReply::Error(code, message) => {
                        let err = json!({"cmd": "DISPATCH", "evt": "ERROR", "data": {"code": code, "message": message}, "nonce": null});
                        write_json(w, OP_FRAME, &err).await.is_ok()
                    }
                    HandshakeReply::Close(code, message) => {
                        let _ = write_close(w, code, &message).await;
                        false
                    }
                    HandshakeReply::Silent | HandshakeReply::Prefixed(..) => true,
                }
            }
            OP_FRAME => {
                let value: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
                if value.get("cmd").and_then(Value::as_str) != Some("SET_ACTIVITY") {
                    self.log(conn, Event::Other(opcode, payload));
                    return true;
                }
                let nonce = value
                    .get("nonce")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let args = value.get("args").cloned().unwrap_or(Value::Null);
                let activity = args.get("activity").cloned().unwrap_or(Value::Null);
                self.log(
                    conn,
                    Event::SetActivity {
                        pid: args.get("pid").cloned().unwrap_or(Value::Null),
                        nonce: nonce.clone(),
                        activity: activity.clone(),
                    },
                );
                let reply = {
                    let mut s = self.lock();
                    s.set_queue
                        .pop_front()
                        .unwrap_or_else(|| s.set_default.clone())
                };
                match reply {
                    Reply::Ack => {
                        let ack = json!({"cmd": "SET_ACTIVITY", "data": activity, "evt": null, "nonce": nonce});
                        write_json(w, OP_FRAME, &ack).await.is_ok()
                    }
                    Reply::Error(code, message) => {
                        let err = json!({"cmd": "SET_ACTIVITY", "evt": "ERROR", "data": {"code": code, "message": message}, "nonce": nonce});
                        write_json(w, OP_FRAME, &err).await.is_ok()
                    }
                    Reply::Close(code, message) => {
                        let _ = write_close(w, code, &message).await;
                        false
                    }
                    Reply::Silent => true,
                    Reply::Raw(bytes) => write_raw(w, &bytes).await.is_ok(),
                }
            }
            OP_PING => write_frame(w, OP_PONG, &payload).await.is_ok(),
            OP_PONG => {
                self.log(conn, Event::Pong(payload));
                true
            }
            _ => {
                self.log(conn, Event::Other(opcode, payload));
                opcode != OP_CLOSE
            }
        }
    }
}

/// Lector propio de frames: `None` ante EOF, error o un tamaño absurdo.
async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Option<(u32, Vec<u8>)> {
    let mut header = [0_u8; 8];
    r.read_exact(&mut header).await.ok()?;
    let opcode = u32::from_le_bytes(header[..4].try_into().ok()?);
    let len = u32::from_le_bytes(header[4..].try_into().ok()?);
    if len > 1 << 20 {
        return None;
    }
    let mut payload = vec![0_u8; usize::try_from(len).ok()?];
    r.read_exact(&mut payload).await.ok()?;
    Some((opcode, payload))
}

/// Bytes de un frame (útil también para construir frames basura en las pruebas).
pub fn frame_bytes(opcode: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + payload.len());
    bytes.extend_from_slice(&opcode.to_le_bytes());
    bytes.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

async fn write_raw<W: AsyncWrite + Unpin>(w: &mut W, bytes: &[u8]) -> std::io::Result<()> {
    w.write_all(bytes).await?;
    w.flush().await
}

async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    opcode: u32,
    payload: &[u8],
) -> std::io::Result<()> {
    write_raw(w, &frame_bytes(opcode, payload)).await
}

async fn write_json<W: AsyncWrite + Unpin>(
    w: &mut W,
    opcode: u32,
    value: &Value,
) -> std::io::Result<()> {
    write_frame(w, opcode, value.to_string().as_bytes()).await
}

async fn write_close<W: AsyncWrite + Unpin>(
    w: &mut W,
    code: i64,
    message: &str,
) -> std::io::Result<()> {
    write_json(w, OP_CLOSE, &json!({"code": code, "message": message})).await
}

/// Qué hay en cada índice del [`MemoryConnector`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// No existe.
    Missing,
    /// Existe pero está ocupado.
    Busy,
    /// Acepta la conexión pero nunca responde.
    Silent,
    /// El servidor simulado.
    Mock,
}

/// Conector en memoria: cada `open` crea un flujo dúplex atendido por el servidor.
#[derive(Debug, Clone)]
pub struct MemoryConnector {
    mock: MockDiscord,
    slots: Arc<Mutex<[Slot; 10]>>,
    opens: Arc<Mutex<Vec<(Instant, u8)>>>,
}

impl MemoryConnector {
    /// Servidor en el índice 0 y nada en el resto.
    pub fn new(mock: &MockDiscord) -> Self {
        let mut slots = [Slot::Missing; 10];
        slots[0] = Slot::Mock;
        Self {
            mock: mock.clone(),
            slots: Arc::new(Mutex::new(slots)),
            opens: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Cambia lo que hay en un índice.
    pub fn set_slot(&self, index: usize, slot: Slot) {
        self.slots.lock().unwrap()[index] = slot;
    }

    /// Todos los índices a `slot`.
    pub fn set_all(&self, slot: Slot) {
        *self.slots.lock().unwrap() = [slot; 10];
    }

    /// Intentos de apertura: `(instante, índice)`.
    pub fn opens(&self) -> Vec<(Instant, u8)> {
        self.opens.lock().unwrap().clone()
    }
}

impl Connector for MemoryConnector {
    type Stream = DuplexStream;

    fn open(&self, index: u8) -> impl Future<Output = Result<Self::Stream, OpenError>> + Send {
        self.opens.lock().unwrap().push((Instant::now(), index));
        let slot = self.slots.lock().unwrap()[usize::from(index)];
        std::future::ready(match slot {
            Slot::Missing => Err(OpenError::NotFound),
            Slot::Busy => Err(OpenError::Busy),
            Slot::Silent => {
                let (client, mut server) = tokio::io::duplex(64 * 1024);
                tokio::spawn(async move {
                    let mut sink = [0_u8; 1024];
                    while matches!(server.read(&mut sink).await, Ok(n) if n > 0) {}
                });
                Ok(client)
            }
            Slot::Mock => {
                let (client, server) = tokio::io::duplex(64 * 1024);
                let mock = self.mock.clone();
                tokio::spawn(async move { mock.serve(server).await });
                Ok(client)
            }
        })
    }
}

/// Prefijo de pipe único para esta prueba (`\\.\pipe\presenceforge-test-<pid>-<n>-`).
pub fn unique_prefix() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        r"\\.\pipe\presenceforge-test-{}-{}-",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Servidor de pipe con nombre que atiende con `mock` todas las conexiones. Al abortar
/// la tarea devuelta el pipe deja de existir (las conexiones abiertas siguen hasta que
/// se corten con [`Control::Drop`]).
#[cfg(windows)]
pub fn spawn_pipe(path: &str, mock: &MockDiscord) -> tokio::task::JoinHandle<()> {
    use tokio::net::windows::named_pipe::ServerOptions;

    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .create(path)
        .expect("crear el pipe simulado");
    let path = path.to_owned();
    let mock = mock.clone();
    tokio::spawn(async move {
        loop {
            if server.connect().await.is_err() {
                return;
            }
            let Ok(next) = ServerOptions::new().create(&path) else {
                return;
            };
            let connected = std::mem::replace(&mut server, next);
            let mock = mock.clone();
            tokio::spawn(async move { mock.serve(connected).await });
        }
    })
}

/// Pipe con una sola instancia ya ocupada por otro cliente: abrirlo da
/// `ERROR_PIPE_BUSY`. Hay que conservar el valor devuelto mientras dure la prueba.
#[cfg(windows)]
pub async fn busy_pipe(
    path: &str,
) -> (
    tokio::net::windows::named_pipe::NamedPipeServer,
    tokio::net::windows::named_pipe::NamedPipeClient,
) {
    use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

    let server = ServerOptions::new()
        .first_pipe_instance(true)
        .max_instances(1)
        .create(path)
        .expect("crear el pipe ocupado");
    let client = ClientOptions::new().open(path).expect("ocupar el pipe");
    server.connect().await.expect("aceptar al ocupante");
    (server, client)
}
