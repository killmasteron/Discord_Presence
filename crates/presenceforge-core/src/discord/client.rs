//! Cliente de Discord: un actor `tokio` que es el único dueño del pipe y reconcilia la
//! presencia **deseada** con la **enviada** (`docs/ARCHITECTURE.md` §4.2).
//!
//! En cada vuelta del bucle el actor compara lo deseado con lo que Discord confirmó:
//!
//! 1. Sin Application ID → limpia (con acuse) y se desconecta.
//! 2. Desconectado → abre `discord-ipc-0..9` y hace el handshake con el primero que
//!    responde. Sin Discord, reintenta con backoff exponencial y *jitter* (1 s → 30 s).
//!    Los handshakes completados se espacian a ≤ 2 por minuto (D-012).
//! 3. Otro Application ID → limpia la presencia (con acuse), cierra y reconecta.
//! 4. Lo deseado ≠ lo confirmado → pide turno al [`Limiter`]; sin turno espera, y al
//!    vencer envía **lo deseado en ese momento** (*coalescing*). Si lo deseado vuelve a
//!    coincidir con lo confirmado no envía nada (deduplicación). Nunca hay más de un
//!    comando en vuelo.
//! 5. `ERROR` de validación → no se reintenta esa actividad; rate limit → backoff;
//!    `CLOSE 4000/4004` → error fatal sin reintentos hasta que cambie el ID; EOF, frame
//!    inválido o sin respuesta en 10 s → reconexión, y tras `READY` se reaplica lo
//!    deseado (respetando el limitador).
//!
//! `pid` es el del proceso real, así que Discord retira la presencia si el proceso
//! muere sin despedirse.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout, timeout_at};

use super::activity::ValidatedActivity;
use super::backoff::{Backoff, BackoffConfig};
use super::error::{ConnectionError, FatalError, NoRuntime};
use super::frame::{Frame, FrameDecoder, Opcode, encode};
use super::later;
use super::limiter::{Limiter, LimiterConfig, MAX_DURATION, Priority, SlidingWindow};
use super::protocol::{
    self, ApplicationId, CloseKind, CloseReason, DiscordUser, Incoming, codes, is_rate_limit_error,
};
use super::transport::Connector;

/// Configuración del cliente. `Default` da los valores de producción; los límites de
/// seguridad (frecuencia de envíos y de handshakes) solo pueden endurecerse.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    limiter: LimiterConfig,
    handshake_window: Duration,
    max_handshakes: usize,
    reconnect: BackoffConfig,
    handshake_timeout: Duration,
    response_timeout: Duration,
    write_timeout: Duration,
    pid: u32,
    seed: u64,
}

impl ClientConfig {
    /// Ventana para contar handshakes completados (D-012).
    pub const HANDSHAKE_WINDOW: Duration = Duration::from_secs(60);
    /// Handshakes completados como máximo por ventana (D-012).
    pub const MAX_HANDSHAKES: usize = 2;

    /// Límites de envío (ya protegidos por su propio suelo de seguridad).
    #[must_use]
    pub fn with_limiter(mut self, limiter: LimiterConfig) -> Self {
        self.limiter = limiter;
        self
    }

    /// Límite de handshakes: la ventana solo crece y el máximo solo baja (mínimo 1).
    #[must_use]
    pub fn with_handshake_limit(mut self, window: Duration, max: usize) -> Self {
        self.handshake_window = self.handshake_window.max(window.min(MAX_DURATION));
        self.max_handshakes = max.clamp(1, self.max_handshakes);
        self
    }

    /// Backoff de reconexión.
    #[must_use]
    pub fn with_reconnect(mut self, reconnect: BackoffConfig) -> Self {
        self.reconnect = reconnect;
        self
    }

    /// Esperas máximas del handshake (hasta `READY`) y de la respuesta a un comando.
    #[must_use]
    pub fn with_timeouts(mut self, handshake: Duration, response: Duration) -> Self {
        let bound = |d: Duration| d.clamp(Duration::from_millis(100), MAX_DURATION);
        self.handshake_timeout = bound(handshake);
        self.response_timeout = bound(response);
        self
    }

    /// `pid` que se envía en `SET_ACTIVITY` (por defecto, el del proceso).
    #[must_use]
    pub fn with_pid(mut self, pid: u32) -> Self {
        self.pid = pid;
        self
    }

    /// Semilla del *jitter* (por defecto, derivada del reloj).
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Límites de envío.
    pub fn limiter(&self) -> &LimiterConfig {
        &self.limiter
    }

    /// `pid` que se envía.
    pub fn pid(&self) -> u32 {
        self.pid
    }
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            limiter: LimiterConfig::default(),
            handshake_window: Self::HANDSHAKE_WINDOW,
            max_handshakes: Self::MAX_HANDSHAKES,
            reconnect: BackoffConfig::default(),
            handshake_timeout: Duration::from_secs(5),
            response_timeout: Duration::from_secs(10),
            write_timeout: Duration::from_secs(5),
            pid: std::process::id(),
            seed: clock_seed(),
        }
    }
}

fn clock_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    u64::try_from(nanos & u128::from(u64::MAX)).unwrap_or(0) ^ u64::from(std::process::id())
}

/// Lo que se quiere tener en Discord. Sustituye por completo a lo anterior
/// (*latest wins*).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Desired {
    /// Application ID con el que conectar; `None` desconecta.
    pub client_id: Option<ApplicationId>,
    /// Actividad a mostrar; `None` limpia la presencia.
    pub activity: Option<ValidatedActivity>,
    /// Urgencia del cambio para el limitador.
    pub priority: Priority,
}

/// Estado de la conexión (lo que muestra la barra superior).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ClientState {
    /// Sin Application ID: no se conecta.
    #[default]
    Idle,
    /// Intentando conectar (`retry_in: None`) o esperando para reintentar.
    Connecting {
        /// Tiempo hasta el siguiente intento.
        retry_in: Option<Duration>,
    },
    /// Ningún pipe de Discord respondió; se reintentará.
    DiscordNotFound {
        /// Tiempo hasta el siguiente intento.
        retry_in: Duration,
    },
    /// Conectado, sin presencia.
    Connected {
        /// Índice del pipe.
        pipe: u8,
    },
    /// Conectado y con la presencia deseada confirmada por Discord.
    PresenceActive {
        /// Índice del pipe.
        pipe: u8,
    },
    /// Discord indicó un rate limit: no se envía nada hasta que venza.
    RateLimited {
        /// Tiempo restante de bloqueo.
        retry_in: Duration,
    },
    /// Error que no se reintenta hasta que cambie la configuración.
    Error(FatalError),
}

/// Actividad rechazada por Discord (`ERROR` como respuesta a `SET_ACTIVITY`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// Código de error RPC.
    pub code: i64,
    /// Mensaje de Discord tal cual (D-009).
    pub message: String,
}

/// Estado observable del cliente.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClientStatus {
    /// Estado de la conexión.
    pub state: ClientState,
    /// Usuario conectado (solo en memoria, D-014).
    pub user: Option<DiscordUser>,
    /// Último rechazo de Discord; se borra con el siguiente envío aceptado.
    pub rejection: Option<Rejection>,
    /// Actividad que Discord confirmó en la conexión actual (`None`: ninguna o limpia).
    pub confirmed: Option<ValidatedActivity>,
}

#[derive(Debug, Default)]
struct Mailbox {
    desired: Desired,
    /// Hubo alguna petición interactiva desde la última lectura del actor.
    interactive: bool,
    /// Fecha límite del apagado ordenado.
    shutdown: Option<Instant>,
}

#[derive(Debug, Default)]
struct Shared {
    mailbox: Mutex<Mailbox>,
    notify: Notify,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Mailbox> {
        // El buzón no tiene invariantes que un pánico pueda romper: se recupera tal cual.
        self.mailbox.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Asa clonable para declarar la presencia deseada y observar el estado.
#[derive(Debug, Clone)]
pub struct ClientHandle {
    shared: Arc<Shared>,
    status: watch::Receiver<ClientStatus>,
}

impl ClientHandle {
    /// Sustituye lo deseado. No bloquea: el actor lo recoge cuando le toca y solo envía
    /// el último estado. Las prioridades se combinan: si alguna petición pendiente fue
    /// interactiva, el envío se trata como interactivo.
    pub fn set_desired(&self, desired: Desired) {
        {
            let mut mailbox = self.shared.lock();
            mailbox.interactive |= desired.priority == Priority::Interactive;
            mailbox.desired = desired;
        }
        self.shared.notify.notify_one();
    }

    /// Suscripción a los cambios de estado.
    pub fn status(&self) -> watch::Receiver<ClientStatus> {
        self.status.clone()
    }

    /// Estado actual.
    pub fn current_status(&self) -> ClientStatus {
        self.status.borrow().clone()
    }
}

/// Dueño del actor. Al soltarlo sin [`DiscordClient::shutdown`] el actor se aborta y el
/// pipe se cierra (Discord retira la presencia al caer la conexión).
#[derive(Debug)]
pub struct DiscordClient {
    handle: ClientHandle,
    task: Option<JoinHandle<()>>,
}

impl DiscordClient {
    /// Arranca el actor en el runtime de `tokio` actual.
    pub fn spawn<C: Connector>(connector: C, config: ClientConfig) -> Result<Self, NoRuntime> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| NoRuntime)?;
        let shared = Arc::new(Shared::default());
        let (status_tx, status_rx) = watch::channel(ClientStatus::default());
        let actor = Actor::new(connector, config, Arc::clone(&shared), status_tx);
        Ok(Self {
            handle: ClientHandle {
                shared,
                status: status_rx,
            },
            task: Some(runtime.spawn(actor.run())),
        })
    }

    /// Asa clonable.
    pub fn handle(&self) -> ClientHandle {
        self.handle.clone()
    }

    /// Ver [`ClientHandle::set_desired`].
    pub fn set_desired(&self, desired: Desired) {
        self.handle.set_desired(desired);
    }

    /// Ver [`ClientHandle::status`].
    pub fn status(&self) -> watch::Receiver<ClientStatus> {
        self.handle.status()
    }

    /// Apagado ordenado: si hay presencia, envía `SET_ACTIVITY` con `null` (respetando
    /// el limitador) y **espera el acuse** antes de cerrar, porque cerrar justo después
    /// de limpiar puede hacer que la limpieza no se aplique. Si no da tiempo dentro de
    /// `limit`, cierra el pipe sin más.
    pub async fn shutdown(mut self, limit: Duration) {
        let deadline = later(Instant::now(), limit);
        self.handle.shared.lock().shutdown = Some(deadline);
        self.handle.shared.notify.notify_one();
        if let Some(mut task) = self.task.take() {
            let margin = later(deadline, Duration::from_secs(1));
            if timeout_at(margin, &mut task).await.is_err() {
                task.abort();
            }
        }
    }
}

impl Drop for DiscordClient {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// Una conexión abierta y con handshake completado (o en curso).
struct Connection<S> {
    stream: S,
    decoder: FrameDecoder,
    buf: Box<[u8]>,
    pipe: u8,
    client_id: ApplicationId,
    session: u64,
    seq: u64,
    write_timeout: Duration,
}

enum HandshakeError {
    Fatal(FatalError),
    RateLimited,
    Failed,
}

impl From<ConnectionError> for HandshakeError {
    fn from(_: ConnectionError) -> Self {
        Self::Failed
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Connection<S> {
    const READ_CHUNK: usize = 4096;

    fn new(
        stream: S,
        pipe: u8,
        client_id: ApplicationId,
        session: u64,
        write_timeout: Duration,
    ) -> Self {
        Self {
            stream,
            decoder: FrameDecoder::new(),
            buf: vec![0; Self::READ_CHUNK].into_boxed_slice(),
            pipe,
            client_id,
            session,
            seq: 0,
            write_timeout,
        }
    }

    /// Lee el siguiente frame. Es seguro cancelarlo (`AsyncReadExt::read` lo es y el
    /// estado parcial vive en el decodificador), así que puede ir dentro de `select!`.
    async fn read_frame(&mut self) -> Result<Frame, ConnectionError> {
        loop {
            if let Some(frame) = self.decoder.next_frame()? {
                return Ok(frame);
            }
            let n = self.stream.read(&mut self.buf).await?;
            if n == 0 {
                self.decoder.finish()?;
                return Err(ConnectionError::Eof);
            }
            self.decoder.push(self.buf.get(..n).unwrap_or_default());
        }
    }

    /// Escribe un frame completo en un único buffer.
    async fn write(&mut self, opcode: Opcode, payload: &[u8]) -> Result<(), ConnectionError> {
        let bytes = encode(opcode, payload)?;
        let stream = &mut self.stream;
        timeout(self.write_timeout, async {
            stream.write_all(&bytes).await?;
            stream.flush().await
        })
        .await
        .map_err(|_| ConnectionError::Timeout)??;
        Ok(())
    }

    fn next_nonce(&mut self) -> String {
        self.seq += 1;
        format!("pf-{}-{}", self.session, self.seq)
    }

    /// Envía el handshake y espera `READY` (respondiendo a los `PING` mientras tanto).
    async fn handshake(&mut self, limit: Duration) -> Result<Option<DiscordUser>, HandshakeError> {
        let payload = protocol::handshake_payload(self.client_id).map_err(ConnectionError::from)?;
        self.write(Opcode::Handshake, &payload).await?;
        let deadline = later(Instant::now(), limit);
        loop {
            let frame = timeout_at(deadline, self.read_frame())
                .await
                .map_err(|_| HandshakeError::Failed)??;
            match frame.opcode {
                Opcode::Frame => match protocol::parse_incoming(&frame.payload) {
                    Ok(Incoming::Ready { user }) => return Ok(user),
                    Ok(Incoming::Error { code, message, .. }) => {
                        return Err(if is_rate_limit_error(code, &message) {
                            HandshakeError::RateLimited
                        } else if code == codes::ERROR_INVALID_CLIENT_ID {
                            HandshakeError::Fatal(FatalError::InvalidClientId)
                        } else {
                            HandshakeError::Failed
                        });
                    }
                    Ok(Incoming::Response { .. } | Incoming::Other) | Err(_) => {}
                },
                Opcode::Close => {
                    return Err(match CloseReason::parse(&frame.payload).kind() {
                        CloseKind::RateLimited => HandshakeError::RateLimited,
                        CloseKind::InvalidClientId => {
                            HandshakeError::Fatal(FatalError::InvalidClientId)
                        }
                        CloseKind::UnsupportedVersion => {
                            HandshakeError::Fatal(FatalError::UnsupportedVersion)
                        }
                        CloseKind::Other => HandshakeError::Failed,
                    });
                }
                Opcode::Ping => self.write(Opcode::Pong, &frame.payload).await?,
                Opcode::Pong => {}
                Opcode::Handshake => return Err(HandshakeError::Failed),
            }
        }
    }
}

/// Lee de la conexión si existe; si no, espera para siempre (rama inactiva de `select!`).
async fn read_or_pending<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Option<Connection<S>>,
) -> Result<Frame, ConnectionError> {
    match conn.as_mut() {
        Some(conn) => conn.read_frame().await,
        None => std::future::pending().await,
    }
}

async fn sleep_or_pending(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// Comando enviado que espera respuesta.
struct InFlight {
    nonce: String,
    activity: Option<ValidatedActivity>,
    deadline: Instant,
}

/// Actividad que Discord rechazó (`None` = la limpieza fue rechazada).
#[derive(Debug)]
struct Rejected(Option<ValidatedActivity>);

/// Siguiente paso decidido por [`Actor::plan`]. Es un valor de vida muy corta (una vuelta
/// del bucle), así que no compensa meter la actividad en una caja.
#[allow(clippy::large_enum_variant)]
enum Step {
    Connect(ApplicationId),
    Send(Option<ValidatedActivity>, Priority),
    Disconnect,
    Wait(Option<Instant>),
    Exit,
}

enum Event {
    Wake,
    Timer,
    Frame(Result<Frame, ConnectionError>),
}

struct Actor<C: Connector> {
    connector: C,
    config: ClientConfig,
    shared: Arc<Shared>,
    status: watch::Sender<ClientStatus>,
    limiter: Limiter,
    handshakes: SlidingWindow,
    backoff: Backoff,
    desired: Desired,
    /// Prioridad acumulada de lo deseado pendiente de enviar.
    pending: Priority,
    shutdown: Option<Instant>,
    conn: Option<Connection<C::Stream>>,
    /// Lo que Discord confirmó en la conexión actual.
    sent: Option<ValidatedActivity>,
    in_flight: Option<InFlight>,
    /// Última actividad rechazada por validación (no se reintenta).
    rejected: Option<Rejected>,
    fatal: Option<(ApplicationId, FatalError)>,
    retry_at: Option<Instant>,
    sessions: u64,
}

impl<C: Connector> Actor<C> {
    fn new(
        connector: C,
        config: ClientConfig,
        shared: Arc<Shared>,
        status: watch::Sender<ClientStatus>,
    ) -> Self {
        Self {
            limiter: Limiter::new(config.limiter),
            handshakes: SlidingWindow::new(config.handshake_window, config.max_handshakes),
            backoff: Backoff::new(config.reconnect, config.seed),
            connector,
            config,
            shared,
            status,
            desired: Desired::default(),
            pending: Priority::Background,
            shutdown: None,
            conn: None,
            sent: None,
            in_flight: None,
            rejected: None,
            fatal: None,
            retry_at: None,
            sessions: 0,
        }
    }

    async fn run(mut self) {
        loop {
            self.read_mailbox();
            let now = Instant::now();
            match self.plan(now) {
                Step::Exit => break,
                Step::Connect(client_id) => self.connect(client_id).await,
                Step::Send(activity, priority) => self.send(activity, priority, now).await,
                Step::Disconnect => self.drop_connection(),
                Step::Wait(deadline) => self.wait(deadline).await,
            }
        }
        self.drop_connection();
        self.publish(ClientState::Idle);
    }

    fn read_mailbox(&mut self) {
        let mut mailbox = self.shared.lock();
        if mailbox.desired.client_id != self.desired.client_id {
            // Otro Application ID: se intenta ya, sin arrastrar esperas ni rechazos.
            self.retry_at = None;
            self.rejected = None;
            self.backoff.reset();
        }
        if mailbox.desired != self.desired {
            self.desired = mailbox.desired.clone();
        }
        if std::mem::take(&mut mailbox.interactive) {
            self.pending = Priority::Interactive;
        }
        if mailbox.shutdown.is_some() {
            self.shutdown = mailbox.shutdown;
        }
    }

    /// Decide el siguiente paso comparando lo deseado con lo confirmado.
    fn plan(&mut self, now: Instant) -> Step {
        if let Some(deadline) = self.shutdown {
            return self.plan_shutdown(deadline, now);
        }
        let Some(client_id) = self.desired.client_id else {
            if self.conn.is_some() {
                return self.clear_then_disconnect(now);
            }
            self.publish(ClientState::Idle);
            return Step::Wait(None);
        };
        let Some(conn) = &self.conn else {
            return self.plan_connect(client_id, now);
        };
        if let Some(in_flight) = &self.in_flight {
            return Step::Wait(Some(in_flight.deadline));
        }
        if conn.client_id != client_id {
            return self.clear_then_disconnect(now);
        }
        self.refresh_connected_state(now);
        if self.desired.activity == self.sent {
            self.pending = Priority::Background;
            return Step::Wait(None);
        }
        if self
            .rejected
            .as_ref()
            .is_some_and(|r| r.0 == self.desired.activity)
        {
            return Step::Wait(None);
        }
        let at = self.limiter.next_allowed(self.pending, now);
        if at > now {
            return Step::Wait(Some(at));
        }
        Step::Send(self.desired.activity.clone(), self.pending)
    }

    fn plan_connect(&mut self, client_id: ApplicationId, now: Instant) -> Step {
        if let Some((id, error)) = self.fatal
            && id == client_id
        {
            self.publish(ClientState::Error(error));
            return Step::Wait(None);
        }
        if let Some(at) = self.retry_at.filter(|&at| at > now) {
            return Step::Wait(Some(at));
        }
        let at = self.handshakes.next_allowed(now);
        if at > now {
            self.publish(ClientState::Connecting {
                retry_in: Some(at.saturating_duration_since(now)),
            });
            self.retry_at = Some(at);
            return Step::Wait(Some(at));
        }
        Step::Connect(client_id)
    }

    /// Apagado: limpiar la presencia (con acuse) si hay tiempo, y salir.
    fn plan_shutdown(&mut self, deadline: Instant, now: Instant) -> Step {
        if now >= deadline || self.conn.is_none() {
            return Step::Exit;
        }
        if let Some(in_flight) = &self.in_flight {
            return Step::Wait(Some(in_flight.deadline.min(deadline)));
        }
        if self.sent.is_none() {
            return Step::Exit;
        }
        let at = self.limiter.next_allowed(Priority::Interactive, now);
        if at > deadline {
            // No da tiempo sin saltarse el limitador: cerrar el pipe basta para que
            // Discord retire la presencia.
            return Step::Exit;
        }
        if at > now {
            return Step::Wait(Some(at));
        }
        Step::Send(None, Priority::Interactive)
    }

    /// Limpia la presencia (si la hay) antes de cerrar la conexión.
    fn clear_then_disconnect(&self, now: Instant) -> Step {
        if let Some(in_flight) = &self.in_flight {
            return Step::Wait(Some(in_flight.deadline));
        }
        if self.sent.is_none() || self.rejected.as_ref().is_some_and(|r| r.0.is_none()) {
            return Step::Disconnect;
        }
        let at = self.limiter.next_allowed(Priority::Interactive, now);
        if at > now {
            return Step::Wait(Some(at));
        }
        Step::Send(None, Priority::Interactive)
    }

    async fn connect(&mut self, client_id: ApplicationId) {
        self.publish(ClientState::Connecting { retry_in: None });
        let mut opened_any = false;
        for index in self.connector.indices() {
            let Ok(stream) = self.connector.open(index).await else {
                continue;
            };
            opened_any = true;
            self.sessions += 1;
            let mut conn = Connection::new(
                stream,
                index,
                client_id,
                self.sessions,
                self.config.write_timeout,
            );
            match conn.handshake(self.config.handshake_timeout).await {
                Ok(user) => {
                    self.handshakes.record(Instant::now());
                    self.backoff.reset();
                    self.retry_at = None;
                    self.sent = None;
                    self.in_flight = None;
                    self.conn = Some(conn);
                    self.status.send_modify(|s| {
                        s.user = user;
                        s.state = ClientState::Connected { pipe: index };
                    });
                    return;
                }
                Err(HandshakeError::Fatal(error)) => {
                    self.fatal = Some((client_id, error));
                    self.publish(ClientState::Error(error));
                    return;
                }
                Err(HandshakeError::RateLimited) => {
                    self.on_rate_limited(Instant::now(), true);
                    return;
                }
                // Probar el siguiente pipe: puede ser otra build de Discord u otro programa.
                Err(HandshakeError::Failed) => {}
            }
        }
        let delay = self.backoff.next_delay();
        self.retry_at = Some(later(Instant::now(), delay));
        self.publish(if opened_any {
            ClientState::Connecting {
                retry_in: Some(delay),
            }
        } else {
            ClientState::DiscordNotFound { retry_in: delay }
        });
    }

    async fn send(
        &mut self,
        activity: Option<ValidatedActivity>,
        priority: Priority,
        now: Instant,
    ) {
        let Some(conn) = self.conn.as_mut() else {
            return;
        };
        if self.limiter.try_acquire(priority, now).is_err() {
            return;
        }
        let nonce = conn.next_nonce();
        let Ok(payload) =
            protocol::set_activity_payload(self.config.pid, &nonce, activity.as_ref())
        else {
            // Imposible con los tipos del núcleo; aun así, no se reintenta en bucle.
            self.rejected = Some(Rejected(activity));
            return;
        };
        match conn.write(Opcode::Frame, &payload).await {
            Ok(()) => {
                if activity == self.desired.activity {
                    self.pending = Priority::Background;
                }
                self.in_flight = Some(InFlight {
                    nonce,
                    activity,
                    deadline: later(now, self.config.response_timeout),
                });
            }
            Err(_) => self.lose_connection(Instant::now()),
        }
    }

    async fn wait(&mut self, deadline: Option<Instant>) {
        let event = {
            let notified = self.shared.notify.notified();
            let conn = &mut self.conn;
            tokio::select! {
                biased;
                frame = read_or_pending(conn) => Event::Frame(frame),
                () = notified => Event::Wake,
                () = sleep_or_pending(deadline) => Event::Timer,
            }
        };
        let now = Instant::now();
        match event {
            Event::Wake => {}
            Event::Timer => {
                if self.in_flight.as_ref().is_some_and(|f| now >= f.deadline) {
                    // Sin respuesta: la conexión no es fiable.
                    self.lose_connection(now);
                }
            }
            Event::Frame(Ok(frame)) => self.on_frame(frame, now).await,
            Event::Frame(Err(_)) => self.lose_connection(now),
        }
    }

    async fn on_frame(&mut self, frame: Frame, now: Instant) {
        match frame.opcode {
            Opcode::Ping => {
                let Some(conn) = self.conn.as_mut() else {
                    return;
                };
                if conn.write(Opcode::Pong, &frame.payload).await.is_err() {
                    self.lose_connection(now);
                }
            }
            Opcode::Pong => {}
            Opcode::Close => self.on_close(&CloseReason::parse(&frame.payload), now),
            // Un handshake del otro lado es una violación del protocolo.
            Opcode::Handshake => self.lose_connection(now),
            Opcode::Frame => match protocol::parse_incoming(&frame.payload) {
                Ok(Incoming::Response { nonce, .. }) => self.on_ack(&nonce, now),
                Ok(Incoming::Error {
                    nonce,
                    code,
                    message,
                }) => self.on_error(nonce.as_deref(), code, message, now),
                // Eventos ajenos o JSON ilegible en un frame bien formado: se ignoran.
                Ok(Incoming::Ready { .. } | Incoming::Other) | Err(_) => {}
            },
        }
    }

    fn on_ack(&mut self, nonce: &str, now: Instant) {
        if self.in_flight.as_ref().is_none_or(|f| f.nonce != nonce) {
            return;
        }
        if let Some(in_flight) = self.in_flight.take() {
            self.sent = in_flight.activity;
        }
        self.limiter.accepted();
        let confirmed = self.sent.clone();
        self.status.send_if_modified(|s| {
            let changed = s.rejection.is_some() || s.confirmed != confirmed;
            s.rejection = None;
            s.confirmed = confirmed;
            changed
        });
        self.refresh_connected_state(now);
    }

    fn on_error(&mut self, nonce: Option<&str>, code: i64, message: String, now: Instant) {
        let ours = nonce.is_some_and(|n| self.in_flight.as_ref().is_some_and(|f| f.nonce == n));
        if is_rate_limit_error(code, &message) {
            if ours {
                // Lo deseado sigue pendiente: se reintentará al vencer el bloqueo.
                self.in_flight = None;
            }
            self.on_rate_limited(now, false);
            return;
        }
        if !ours {
            return;
        }
        let Some(in_flight) = self.in_flight.take() else {
            return;
        };
        let was_clear = in_flight.activity.is_none();
        self.rejected = Some(Rejected(in_flight.activity));
        self.status
            .send_modify(|s| s.rejection = Some(Rejection { code, message }));
        if was_clear {
            // Si Discord no acepta limpiar, cerrar la conexión retira la presencia.
            self.drop_connection();
        }
    }

    fn on_close(&mut self, reason: &CloseReason, now: Instant) {
        let client_id = self.conn.as_ref().map(|c| c.client_id);
        match reason.kind() {
            CloseKind::RateLimited => {
                self.drop_connection();
                self.on_rate_limited(now, true);
            }
            CloseKind::InvalidClientId | CloseKind::UnsupportedVersion => {
                let error = if reason.kind() == CloseKind::InvalidClientId {
                    FatalError::InvalidClientId
                } else {
                    FatalError::UnsupportedVersion
                };
                self.drop_connection();
                if let Some(id) = client_id {
                    self.fatal = Some((id, error));
                }
                self.publish(ClientState::Error(error));
            }
            CloseKind::Other => self.lose_connection(now),
        }
    }

    /// Rate limit: bloquea los envíos y, si la conexión se perdió, también la reconexión.
    fn on_rate_limited(&mut self, now: Instant, disconnected: bool) {
        let until = self.limiter.rate_limited(now);
        if disconnected {
            self.retry_at = Some(until);
        }
        self.publish(ClientState::RateLimited {
            retry_in: until.saturating_duration_since(now),
        });
    }

    /// Conexión perdida: se reintenta con backoff y, tras `READY`, se reaplica lo deseado.
    fn lose_connection(&mut self, now: Instant) {
        self.drop_connection();
        let delay = self.backoff.next_delay();
        self.retry_at = Some(later(now, delay));
        self.publish(ClientState::Connecting {
            retry_in: Some(delay),
        });
    }

    fn drop_connection(&mut self) {
        self.conn = None;
        self.sent = None;
        self.in_flight = None;
        self.status.send_if_modified(|s| {
            let changed = s.user.is_some() || s.confirmed.is_some();
            s.user = None;
            s.confirmed = None;
            changed
        });
    }

    /// Estado mientras hay conexión: el bloqueo por rate limit manda sobre lo demás.
    fn refresh_connected_state(&self, now: Instant) {
        let Some(conn) = &self.conn else {
            return;
        };
        let state = if let Some(until) = self.limiter.blocked_until(now) {
            if matches!(self.status.borrow().state, ClientState::RateLimited { .. }) {
                return;
            }
            ClientState::RateLimited {
                retry_in: until.saturating_duration_since(now),
            }
        } else if self.sent.is_some() {
            ClientState::PresenceActive { pipe: conn.pipe }
        } else {
            ClientState::Connected { pipe: conn.pipe }
        };
        self.publish(state);
    }

    fn publish(&self, state: ClientState) {
        self.status.send_if_modified(|s| {
            if s.state == state {
                false
            } else {
                s.state = state;
                true
            }
        });
    }
}
