//! Motor: dueño del estado de la aplicación (`docs/ARCHITECTURE.md` §5).
//!
//! Guarda la configuración, la biblioteca, el estado persistente, el historial de
//! deshacer y la automatización. Cada cambio (orden del usuario o temporizador) termina
//! en [`Core::apply`], que decide el preset efectivo, lo renderiza, lo valida y, si
//! cambió algo, entrega lo deseado al cliente de Discord. Un único bucle asíncrono
//! despierta en el siguiente instante relevante (rotación, frontera de horario, refresco
//! de plantilla, sondeo de procesos o guardado pendiente).
//!
//! Todo lo externo se inyecta (reloj, zona horaria, destino de la presencia, eventos
//! hacia la UI, lista de procesos), así que el motor se prueba entero con tiempo
//! simulado y sin Discord.

pub mod automation;
pub mod render;
pub mod view;

use std::collections::{HashSet, VecDeque};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use thiserror::Error;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use crate::config::{Config, Locale, Mode, State, WindowGeometry};
use crate::discord::backoff::SplitMix64;
use crate::discord::{ClientHandle, ClientStatus, Desired, NoRuntime, Priority};
use crate::library::{LibraryError, PresetsDoc};
use crate::preset::{ActivityTemplate, Preset, PresetError, PresetId, TimeMode};
use crate::store::history::History;
use crate::store::pfpreset::{self, ImportError};
use crate::store::{LoadSource, Store, StoreError};
use crate::template::{Lang, TemplateContext};
use crate::time::{LocalInstant, LocalOffset};

use automation::{
    Candidates, ProcessWatcher, RotationState, Source, active_schedule, matching_process_rule,
    next_minute_boundary, resolve,
};
use render::render_activity;
use view::{
    ActivityView, EffectiveView, IssueView, PresetView, PreviewView, Snapshot, StatusView, Toast,
    ToastLevel, TrayModel,
};

/// Retardo del guardado tras un cambio (agrupa ráfagas de ediciones).
pub const SAVE_DELAY_MS: i64 = 400;
/// Reintento si un guardado falla.
pub const SAVE_RETRY_MS: i64 = 5_000;
/// El bucle nunca duerme más que esto (tolera saltos del reloj y suspensiones).
pub const MAX_SLEEP: Duration = Duration::from_secs(60);
/// Recientes que se recuerdan para la bandeja.
pub const RECENT_MAX: usize = 5;

/// Reloj de pared en ms Unix.
pub trait Clock: Send + Sync + 'static {
    /// Ahora.
    fn now_ms(&self) -> i64;
}

/// Reloj del sistema.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    }
}

/// Destino de la presencia deseada (el cliente de Discord).
pub trait PresenceSink: Send + Sync + 'static {
    /// Sustituye lo deseado.
    fn set_desired(&self, desired: Desired);
}

impl PresenceSink for ClientHandle {
    fn set_desired(&self, desired: Desired) {
        Self::set_desired(self, desired);
    }
}

/// Lista de procesos en ejecución (solo nombres de ejecutable).
pub trait ProcessLister: Send + Sync + 'static {
    /// Nombres normalizados con [`automation::exe_key`].
    fn running(&self) -> io::Result<HashSet<String>>;
}

/// Sin procesos (pruebas o sistemas sin soporte).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoProcesses;

impl ProcessLister for NoProcesses {
    fn running(&self) -> io::Result<HashSet<String>> {
        Ok(HashSet::new())
    }
}

/// Evento hacia la UI (o la bandeja).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineEvent {
    /// Cambió algún documento.
    Snapshot(Box<Snapshot>),
    /// Cambió el estado en vivo.
    Status(StatusView),
    /// Aviso.
    Toast(Toast),
}

/// Receptor de eventos.
pub trait EventSink: Send + Sync + 'static {
    /// Se llama fuera de cualquier bloqueo del motor.
    fn emit(&self, event: EngineEvent);
}

/// Error de una orden, con un mensaje para personas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct EngineError {
    /// Mensaje en español.
    pub message: String,
}

impl EngineError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

macro_rules! engine_error_from {
    ($($t:ty),*) => {$(
        impl From<$t> for EngineError {
            fn from(e: $t) -> Self {
                Self::new(e.to_string())
            }
        }
    )*};
}
engine_error_from!(LibraryError, ImportError, PresetError, StoreError);

/// Dependencias del motor.
#[derive(Clone)]
pub struct EngineDeps {
    /// Carpeta de datos.
    pub store: Store,
    /// Reloj.
    pub clock: Arc<dyn Clock>,
    /// Zona horaria.
    pub offset: Arc<dyn LocalOffset>,
    /// Cliente de Discord.
    pub presence: Arc<dyn PresenceSink>,
    /// Estado del cliente de Discord.
    pub status: watch::Receiver<ClientStatus>,
    /// Eventos hacia la UI.
    pub events: Arc<dyn EventSink>,
    /// Procesos en ejecución.
    pub processes: Arc<dyn ProcessLister>,
    /// Semilla de lo aleatorio (ids, rotación, `{random}`).
    pub seed: u64,
    /// Idioma del sistema (para `Locale::System`).
    pub system_lang: Lang,
}

impl std::fmt::Debug for EngineDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineDeps")
            .field("store", &self.store)
            .field("seed", &self.seed)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Active {
    id: PresetId,
    source: Source,
    activated_ms: i64,
    seed: u64,
}

#[derive(Debug, Default, Clone, Copy)]
struct Dirty {
    config: bool,
    presets: bool,
    state: bool,
}

#[derive(Debug)]
struct Core {
    config: Config,
    presets: Arc<PresetsDoc>,
    state: State,
    history: History<PresetsDoc>,
    rng: SplitMix64,
    rotation: RotationState,
    processes: ProcessWatcher,
    next_poll: Option<i64>,
    effective: Option<Active>,
    errors: Vec<IssueView>,
    refresh_at: Option<i64>,
    sent: Option<Desired>,
    dirty: Dirty,
    save_at: Option<i64>,
    recent: VecDeque<PresetId>,
    client: ClientStatus,
    last_status: Option<StatusView>,
    system_lang: Lang,
    stopped: bool,
    events: Vec<EngineEvent>,
    snapshot_pending: bool,
}

impl Core {
    fn lang(&self) -> Lang {
        match self.config.locale {
            Locale::Es => Lang::Es,
            Locale::En => Lang::En,
            Locale::System => self.system_lang,
        }
    }

    fn automatic(&self) -> bool {
        self.state.mode == Mode::Automatic
    }

    fn process_rules_active(&self) -> bool {
        self.automatic() && self.config.process_rules.iter().any(|r| r.enabled)
    }

    fn mark(&mut self, now: i64, which: impl FnOnce(&mut Dirty)) {
        which(&mut self.dirty);
        self.save_at = Some(self.save_at.unwrap_or(now + SAVE_DELAY_MS));
    }

    fn toast(&mut self, level: ToastLevel, message: impl Into<String>, code: Option<&str>) {
        self.events.push(EngineEvent::Toast(Toast {
            level,
            message: message.into(),
            code: code.map(str::to_owned),
        }));
    }

    /// Edita la biblioteca registrando el paso en el historial si algo cambió.
    fn edit_presets<T>(
        &mut self,
        key: Option<&str>,
        now: i64,
        f: impl FnOnce(&mut PresetsDoc, &mut SplitMix64) -> Result<T, LibraryError>,
    ) -> Result<T, EngineError> {
        let before = Arc::clone(&self.presets);
        let mut next = (*before).clone();
        let result = f(&mut next, &mut self.rng)?;
        if next != *before {
            self.history.record(before, key, now);
            self.presets = Arc::new(next);
            self.mark(now, |d| d.presets = true);
            self.push_snapshot_later();
        }
        Ok(result)
    }

    fn push_snapshot_later(&mut self) {
        // Se construye en `finish`, una sola vez por orden.
        self.snapshot_pending = true;
    }

    fn effective_view(&self) -> Option<EffectiveView> {
        self.effective.as_ref().map(|a| EffectiveView {
            id: a.id.clone(),
            source: a.source,
            activated_ms: a.activated_ms,
            errors: self.errors.clone(),
        })
    }

    fn status_view(&self) -> StatusView {
        StatusView::new(
            &self.client,
            self.config.show_avatar,
            self.effective_view(),
            if self.automatic() {
                self.rotation.next_at()
            } else {
                None
            },
        )
    }

    fn snapshot(&self, store: &Store) -> Snapshot {
        Snapshot {
            config: self.config.clone(),
            state: self.state.clone(),
            presets: self
                .presets
                .presets
                .iter()
                .map(|p| PresetView {
                    builtin_status: self.presets.status(p),
                    preset: p.clone(),
                })
                .collect(),
            status: self.status_view(),
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            data_dir: store.dir().root.display().to_string(),
            portable: store.dir().portable,
            version: crate::VERSION.to_owned(),
        }
    }

    /// Decide el preset efectivo, lo renderiza y devuelve lo deseado si cambió.
    fn apply(&mut self, now: i64, offset: &dyn LocalOffset, priority: Priority) -> Option<Desired> {
        let presets = Arc::clone(&self.presets);
        let exists = |id: &PresetId| presets.get(id).is_some();
        let local = LocalInstant::new(now, offset);
        let automatic = self.automatic();

        let schedule = automatic
            .then(|| active_schedule(&self.config.schedules, local, exists))
            .flatten()
            .map(|r| r.preset.clone());
        let rotation = if automatic {
            self.rotation
                .tick(&self.config.rotation, exists, now, &mut self.rng)
                .cloned()
        } else {
            self.rotation.reset();
            None
        };
        if !self.process_rules_active() {
            self.processes.reset();
            self.next_poll = None;
        } else if self.next_poll.is_none() {
            self.next_poll = Some(now);
        }
        let process = self.processes.confirmed().filter(|id| exists(id)).cloned();
        let manual = self.state.manual_preset.clone().filter(|id| exists(id));

        let target = resolve(
            self.state.mode,
            self.state.paused,
            Candidates {
                manual: manual.as_ref(),
                process: process.as_ref(),
                schedule: schedule.as_ref(),
                rotation: rotation.as_ref(),
            },
        );

        match target {
            Some((id, source)) => match self.effective.as_mut() {
                Some(active) if active.id == id => active.source = source,
                _ => self.activate_now(id, source, now),
            },
            None => self.effective = None,
        }

        let current = self
            .effective
            .as_ref()
            .and_then(|a| presets.get(&a.id).map(|p| (a, p)));
        let (activity, client_id) = if let Some((active, preset)) = current {
            let rendered = self.render(preset, &preset.activity, active, local);
            self.refresh_at = rendered.refresh_at;
            let validation = rendered.activity.validate();
            self.errors = validation.errors().map(IssueView::from).collect();
            let client_id = preset
                .app_id()
                .ok()
                .flatten()
                .or_else(|| self.config.app_id());
            (validation.activity().cloned(), client_id)
        } else {
            self.refresh_at = None;
            self.errors.clear();
            (None, self.config.app_id())
        };

        self.queue_status();
        let desired = Desired {
            client_id,
            activity,
            priority,
        };
        let same = self
            .sent
            .as_ref()
            .is_some_and(|s| s.client_id == desired.client_id && s.activity == desired.activity);
        if same {
            return None;
        }
        self.sent = Some(desired.clone());
        Some(desired)
    }

    fn activate_now(&mut self, id: PresetId, source: Source, now: i64) {
        let key = id.as_str().to_owned();
        *self.state.counters.entry(key.clone()).or_insert(0) += 1;
        if let Some(preset) = self.presets.get(&id)
            && preset.activity.time == TimeMode::Persistent
        {
            self.state
                .persistent_starts
                .entry(key)
                .or_insert_with(|| u64::try_from(now).unwrap_or(0));
        }
        self.recent.retain(|r| *r != id);
        self.recent.push_front(id.clone());
        self.recent.truncate(RECENT_MAX);
        self.effective = Some(Active {
            id,
            source,
            activated_ms: now,
            seed: self.rng.next_u64(),
        });
        self.mark(now, |d| d.state = true);
    }

    fn render(
        &self,
        preset: &Preset,
        template: &ActivityTemplate,
        active: &Active,
        local: LocalInstant,
    ) -> render::RenderedActivity {
        let ctx = TemplateContext {
            now: local,
            activated_ms: active.activated_ms,
            preset: &preset.title,
            counter: self
                .state
                .counters
                .get(preset.id.as_str())
                .copied()
                .unwrap_or(0),
            seed: active.seed,
            lang: self.lang(),
        };
        let persistent = self
            .state
            .persistent_starts
            .get(preset.id.as_str())
            .and_then(|&v| i64::try_from(v).ok());
        render_activity(template, &ctx, persistent)
    }

    fn queue_status(&mut self) {
        let view = self.status_view();
        if self.last_status.as_ref() != Some(&view) {
            self.last_status = Some(view.clone());
            self.events.push(EngineEvent::Status(view));
        }
    }

    fn next_wake(&self, now: i64) -> Option<i64> {
        let automatic = self.automatic();
        let schedules = automatic && self.config.schedules.iter().any(|r| r.enabled);
        [
            automatic.then(|| self.rotation.next_at()).flatten(),
            schedules.then(|| next_minute_boundary(now)),
            self.refresh_at,
            self.next_poll,
            self.save_at,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Toma los documentos pendientes de guardar.
    fn take_dirty(&mut self) -> (Option<Config>, Option<Arc<PresetsDoc>>, Option<State>) {
        let dirty = std::mem::take(&mut self.dirty);
        self.save_at = None;
        (
            dirty.config.then(|| self.config.clone()),
            dirty.presets.then(|| Arc::clone(&self.presets)),
            dirty.state.then(|| self.state.clone()),
        )
    }

    fn finish(&mut self, store: &Store) -> Vec<EngineEvent> {
        let mut events = std::mem::take(&mut self.events);
        if std::mem::take(&mut self.snapshot_pending) {
            // La instantánea ya incluye el estado en vivo.
            events.retain(|e| !matches!(e, EngineEvent::Status(_)));
            events.insert(0, EngineEvent::Snapshot(Box::new(self.snapshot(store))));
        }
        events
    }
}

struct Inner {
    core: Mutex<Core>,
    wake: Notify,
    deps: EngineDeps,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner").finish_non_exhaustive()
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> i64 {
        self.deps.clock.now_ms()
    }

    /// Ejecuta una orden: muta, reaplica y entrega lo deseado **con el bloqueo puesto**;
    /// los eventos se emiten fuera.
    fn run<T>(
        &self,
        priority: Priority,
        f: impl FnOnce(&mut Core, i64) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let now = self.now();
        let (result, events) = {
            let mut core = self.lock();
            let result = f(&mut core, now);
            let desired = core.apply(now, self.deps.offset.as_ref(), priority);
            self.hand_over(desired);
            let events = core.finish(&self.deps.store);
            (result, events)
        };
        self.deliver(events);
        self.wake.notify_one();
        result
    }

    /// Entrega lo deseado al cliente. Se llama con el bloqueo del motor puesto: así el
    /// orden de entrega es el de cálculo y un `tick` atrasado no puede pisar una orden
    /// posterior (p. ej. «Pausar» justo cuando vence la rotación). No bloquea: solo toma
    /// un instante el buzón del cliente, cuyo actor nunca toma el bloqueo del motor.
    fn hand_over(&self, desired: Option<Desired>) {
        if let Some(desired) = desired {
            self.deps.presence.set_desired(desired);
        }
    }

    fn deliver(&self, events: Vec<EngineEvent>) {
        for event in events {
            self.deps.events.emit(event);
        }
    }

    fn save(&self, now: i64) {
        let (config, presets, state) = self.lock().take_dirty();
        let store = &self.deps.store;
        let mut failed = None;
        if let Some(config) = &config
            && let Err(e) = store.save(config, now)
        {
            failed = Some(e);
        }
        if let Some(presets) = &presets
            && let Err(e) = store.save(presets.as_ref(), now)
        {
            failed = Some(e);
        }
        if let Some(state) = &state
            && let Err(e) = store.save(state, now)
        {
            failed = Some(e);
        }
        if let Some(error) = failed {
            let events = {
                let mut core = self.lock();
                core.dirty.config |= config.is_some();
                core.dirty.presets |= presets.is_some();
                core.dirty.state |= state.is_some();
                core.save_at = Some(now + SAVE_RETRY_MS);
                core.toast(
                    ToastLevel::Error,
                    format!("No se pudieron guardar los cambios: {error}. Se reintentará."),
                    Some("saveFailed"),
                );
                core.finish(&self.deps.store)
            };
            self.deliver(events);
        }
    }

    /// Un paso del bucle: sondeo de procesos, reaplicación y guardado.
    fn tick(&self) {
        let now = self.now();
        let poll = {
            let core = self.lock();
            core.next_poll.is_some_and(|at| now >= at)
        };
        let running = if poll {
            self.deps.processes.running().ok()
        } else {
            None
        };
        let (events, save) = {
            let mut core = self.lock();
            if poll {
                let presets = Arc::clone(&core.presets);
                let seen = running.as_ref().and_then(|running| {
                    matching_process_rule(&core.config.process_rules, running, |id| {
                        presets.get(id).is_some()
                    })
                    .map(|r| r.preset.clone())
                });
                core.processes.observe(seen);
                let every = i64::from(core.config.process_poll_secs.clamp(
                    *Config::PROCESS_POLL_RANGE.start(),
                    *Config::PROCESS_POLL_RANGE.end(),
                )) * 1000;
                core.next_poll = Some(now + every);
            }
            let desired = core.apply(now, self.deps.offset.as_ref(), Priority::Background);
            self.hand_over(desired);
            let save = core.save_at.is_some_and(|at| now >= at);
            (core.finish(&self.deps.store), save)
        };
        self.deliver(events);
        if save {
            self.save(now);
        }
    }

    fn client_changed(&self, status: ClientStatus) {
        let events = {
            let mut core = self.lock();
            core.client = status;
            core.queue_status();
            core.finish(&self.deps.store)
        };
        self.deliver(events);
    }
}

async fn run_loop(inner: Arc<Inner>, mut status: watch::Receiver<ClientStatus>) {
    let mut status_open = true;
    loop {
        let sleep = {
            let core = inner.lock();
            if core.stopped {
                return;
            }
            let now = inner.now();
            core.next_wake(now).map_or(MAX_SLEEP, |at| {
                Duration::from_millis(u64::try_from(at - now).unwrap_or(0)).min(MAX_SLEEP)
            })
        };
        tokio::select! {
            () = inner.wake.notified() => {}
            () = tokio::time::sleep(sleep) => inner.tick(),
            changed = status.changed(), if status_open => {
                if changed.is_ok() {
                    let current = status.borrow_and_update().clone();
                    inner.client_changed(current);
                } else {
                    status_open = false;
                }
            }
        }
    }
}

/// Asa clonable para dar órdenes al motor.
#[derive(Debug, Clone)]
pub struct EngineHandle {
    inner: Arc<Inner>,
}

/// Dueño del bucle del motor.
#[derive(Debug)]
pub struct Engine {
    handle: EngineHandle,
    task: Option<JoinHandle<()>>,
}

impl Engine {
    /// Carga los documentos (con recuperación), sincroniza los predeterminados, aplica el
    /// estado inicial y arranca el bucle. Debe llamarse dentro de un runtime de tokio.
    pub fn start(deps: EngineDeps) -> Result<Self, NoRuntime> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| NoRuntime)?;
        let now = deps.clock.now_ms();
        let mut rng = SplitMix64::new(deps.seed);
        let mut toasts = Vec::new();
        let mut dirty = Dirty::default();

        let config = deps.store.load::<Config>(now);
        let presets = deps.store.load::<PresetsDoc>(now);
        let state = deps.store.load::<State>(now);
        for (source, notice) in [
            (config.source, &config.notice),
            (presets.source, &presets.notice),
            (state.source, &state.notice),
        ] {
            let Some(notice) = notice else { continue };
            // Sin copias válidas no hay nada recuperado: que el aviso no diga lo contrario.
            if source == LoadSource::Defaults {
                toasts.push((ToastLevel::Error, notice.clone(), "loadDefaults"));
            } else {
                toasts.push((ToastLevel::Warning, notice.clone(), "loadRecovered"));
            }
        }
        dirty.config = config.source != LoadSource::Primary;
        dirty.presets = presets.source != LoadSource::Primary;
        dirty.state = state.source != LoadSource::Primary;

        let mut config = config.value;
        if !config.sanitize().is_empty() {
            dirty.config = true;
        }
        let mut doc = if presets.source == LoadSource::Fresh {
            PresetsDoc::with_builtins(&mut rng)
        } else {
            presets.value
        };
        if !doc.sanitize(&mut rng).is_empty() {
            dirty.presets = true;
        }
        let updated = doc.sync_builtins(&mut rng);
        if !updated.is_empty() {
            dirty.presets = true;
            toasts.push((
                ToastLevel::Info,
                format!("Presets por defecto actualizados: {}", updated.join(", ")),
                "builtinsUpdated",
            ));
        }

        let client = deps.status.borrow().clone();
        let mut core = Core {
            config,
            presets: Arc::new(doc),
            state: state.value,
            history: History::default(),
            rng,
            rotation: RotationState::default(),
            processes: ProcessWatcher::default(),
            next_poll: None,
            effective: None,
            errors: Vec::new(),
            refresh_at: None,
            sent: None,
            dirty,
            save_at: (dirty.config || dirty.presets || dirty.state).then_some(now + SAVE_DELAY_MS),
            recent: VecDeque::new(),
            client,
            last_status: None,
            system_lang: deps.system_lang,
            stopped: false,
            events: Vec::new(),
            snapshot_pending: false,
        };
        for (level, message, code) in toasts {
            core.toast(level, message, Some(code));
        }
        let desired = core.apply(now, deps.offset.as_ref(), Priority::Interactive);
        let events = core.finish(&deps.store);

        let status = deps.status.clone();
        let inner = Arc::new(Inner {
            core: Mutex::new(core),
            wake: Notify::new(),
            deps,
        });
        inner.hand_over(desired);
        inner.deliver(events);
        let task = runtime.spawn(run_loop(Arc::clone(&inner), status));
        Ok(Self {
            handle: EngineHandle { inner },
            task: Some(task),
        })
    }

    /// Asa para dar órdenes.
    pub fn handle(&self) -> EngineHandle {
        self.handle.clone()
    }

    /// Detiene el bucle y guarda lo pendiente.
    pub async fn shutdown(mut self) {
        {
            self.handle.inner.lock().stopped = true;
        }
        self.handle.inner.wake.notify_one();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
        let now = self.handle.inner.now();
        self.handle.inner.save(now);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl EngineHandle {
    /// Estado completo para la UI.
    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().snapshot(&self.inner.deps.store)
    }

    /// Configuración actual.
    pub fn config(&self) -> Config {
        self.inner.lock().config.clone()
    }

    /// Estado persistente actual.
    pub fn state(&self) -> State {
        self.inner.lock().state.clone()
    }

    /// Estado en vivo.
    pub fn status(&self) -> StatusView {
        self.inner.lock().status_view()
    }

    /// Lo que muestra la bandeja.
    pub fn tray_model(&self) -> TrayModel {
        let core = self.inner.lock();
        let title = |id: &PresetId| core.presets.get(id).map(|p| p.title.clone());
        let favorites: Vec<(PresetId, String)> = core
            .presets
            .presets
            .iter()
            .filter(|p| p.favorite)
            .take(12)
            .map(|p| (p.id.clone(), p.title.clone()))
            .collect();
        let recent = core
            .recent
            .iter()
            .filter(|id| !favorites.iter().any(|(f, _)| f == *id))
            .filter_map(|id| title(id).map(|t| (id.clone(), t)))
            .collect();
        TrayModel {
            favorites,
            recent,
            paused: core.state.paused,
            effective: core.effective.as_ref().map(|a| a.id.clone()),
            effective_title: core.effective.as_ref().and_then(|a| title(&a.id)),
            automatic: core.automatic(),
            active: matches!(
                core.client.state,
                crate::discord::ClientState::PresenceActive { .. }
            ),
        }
    }

    /// Crea un preset del usuario.
    pub fn preset_create(&self, preset: Preset) -> Result<PresetId, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, rng| doc.create(preset, rng))
        })
    }

    /// Guarda cambios de un preset. `edit_key` agrupa ediciones seguidas del mismo campo
    /// en un solo paso de deshacer.
    pub fn preset_update(&self, preset: Preset, edit_key: Option<&str>) -> Result<(), EngineError> {
        let key = edit_key.map(|k| format!("{}/{k}", preset.id));
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(key.as_deref(), now, |doc, _| doc.update(preset))
        })
    }

    /// Borra un preset.
    pub fn preset_delete(&self, id: &PresetId) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, _| doc.delete(id).map(drop))?;
            if core.state.manual_preset.as_ref() == Some(id) {
                core.state.manual_preset = None;
                core.mark(now, |d| d.state = true);
            }
            Ok(())
        })
    }

    /// Duplica un preset.
    pub fn preset_duplicate(&self, id: &PresetId, suffix: &str) -> Result<PresetId, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, rng| doc.duplicate(id, suffix, rng))
        })
    }

    /// Reordena la biblioteca.
    pub fn preset_reorder(&self, order: &[PresetId]) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, _| doc.reorder(order))
        })
    }

    /// Marca o desmarca un favorito.
    pub fn preset_set_favorite(&self, id: &PresetId, favorite: bool) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, _| doc.set_favorite(id, favorite))
        })
    }

    /// Restablece un preset por defecto.
    pub fn preset_reset(&self, id: &PresetId) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, _| doc.reset(id))
        })
    }

    /// Restablece todos los predeterminados (recrea los borrados). Devuelve cuántos.
    pub fn presets_reset_builtin(&self) -> Result<usize, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.edit_presets(None, now, |doc, rng| Ok(doc.reset_all_builtins(rng)))
        })
    }

    /// Deshace el último cambio de la biblioteca.
    pub fn undo(&self) -> Result<bool, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            let current = Arc::clone(&core.presets);
            Ok(core.history.undo(current).is_some_and(|previous| {
                core.presets = previous;
                core.mark(now, |d| d.presets = true);
                core.push_snapshot_later();
                true
            }))
        })
    }

    /// Rehace.
    pub fn redo(&self) -> Result<bool, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            let current = Arc::clone(&core.presets);
            Ok(core.history.redo(current).is_some_and(|next| {
                core.presets = next;
                core.mark(now, |d| d.presets = true);
                core.push_snapshot_later();
                true
            }))
        })
    }

    /// Importa un `.pfpreset` (todo o nada).
    pub fn import(&self, bytes: &[u8]) -> Result<Vec<PresetId>, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            let mut doc = (*core.presets).clone();
            let ids = pfpreset::import_into(&mut doc, bytes, &mut core.rng)?;
            let before = std::mem::replace(&mut core.presets, Arc::new(doc));
            core.history.record(before, None, now);
            core.mark(now, |d| d.presets = true);
            core.push_snapshot_later();
            Ok(ids)
        })
    }

    /// Exporta presets (todos si `ids` está vacío).
    pub fn export(&self, ids: &[PresetId], include_app_id: bool) -> Result<String, EngineError> {
        let core = self.inner.lock();
        let selected: Vec<&Preset> = if ids.is_empty() {
            core.presets.presets.iter().collect()
        } else {
            ids.iter()
                .map(|id| {
                    core.presets
                        .get(id)
                        .ok_or_else(|| EngineError::from(LibraryError::NotFound))
                })
                .collect::<Result<_, _>>()?
        };
        let now = u64::try_from(self.inner.now()).unwrap_or(0);
        Ok(pfpreset::export(&selected, include_app_id, now))
    }

    /// Vista previa de una plantilla (aún sin guardar).
    pub fn preview(
        &self,
        id: Option<&PresetId>,
        title: &str,
        template: &ActivityTemplate,
    ) -> PreviewView {
        let now = self.inner.now();
        let core = self.inner.lock();
        let active = core
            .effective
            .clone()
            .filter(|a| Some(&a.id) == id)
            .unwrap_or_else(|| Active {
                id: id
                    .cloned()
                    .unwrap_or_else(|| PresetId::generate(&mut SplitMix64::new(0))),
                source: Source::Manual,
                activated_ms: now,
                seed: 0,
            });
        let preset = Preset {
            id: active.id.clone(),
            title: title.to_owned(),
            tags: Vec::new(),
            favorite: false,
            app_id: None,
            builtin: None,
            activity: template.clone(),
        };
        let local = LocalInstant::new(now, self.inner.deps.offset.as_ref());
        let rendered = core.render(&preset, template, &active, local);
        let validation = rendered.activity.validate();
        let activity = validation.activity().map_or_else(
            || ActivityView::from(&rendered.activity),
            |v| ActivityView::from(v.activity()),
        );
        PreviewView {
            activity,
            valid: validation.is_valid(),
            issues: validation.issues().iter().map(IssueView::from).collect(),
            template_issues: rendered.template_issues,
            payload: validation
                .activity()
                .and_then(|v| v.to_json().ok())
                .unwrap_or_default(),
        }
    }

    /// Activa un preset a mano (pasa a modo Manual y quita la pausa).
    pub fn activate(&self, id: &PresetId) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            if core.presets.get(id).is_none() {
                return Err(LibraryError::NotFound.into());
            }
            if core.state.mode == Mode::Manual && core.state.manual_preset.as_ref() == Some(id) {
                // Reactivar el mismo reinicia el tiempo.
                core.effective = None;
            }
            core.state.mode = Mode::Manual;
            core.state.manual_preset = Some(id.clone());
            core.state.paused = false;
            core.mark(now, |d| d.state = true);
            core.push_snapshot_later();
            Ok(())
        })
    }

    /// Quita el preset manual (la presencia se limpia en modo Manual).
    pub fn deactivate(&self) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.state.manual_preset = None;
            core.mark(now, |d| d.state = true);
            core.push_snapshot_later();
            Ok(())
        })
    }

    /// Pausa o reanuda.
    pub fn set_paused(&self, paused: bool) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            if core.state.paused != paused {
                core.state.paused = paused;
                core.mark(now, |d| d.state = true);
                core.push_snapshot_later();
            }
            Ok(())
        })
    }

    /// Alterna la pausa; devuelve el nuevo estado.
    pub fn toggle_pause(&self) -> Result<bool, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            core.state.paused = !core.state.paused;
            core.mark(now, |d| d.state = true);
            core.push_snapshot_later();
            Ok(core.state.paused)
        })
    }

    /// Siguiente preset: en Automático avanza la rotación; en Manual activa el siguiente
    /// de la biblioteca.
    pub fn next_preset(&self) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            if core.automatic() {
                let presets = Arc::clone(&core.presets);
                core.rotation.advance(
                    &core.config.rotation,
                    |id| presets.get(id).is_some(),
                    now,
                    &mut core.rng,
                );
                return Ok(());
            }
            let list = &core.presets.presets;
            if list.is_empty() {
                return Ok(());
            }
            let position = core
                .state
                .manual_preset
                .as_ref()
                .and_then(|id| list.iter().position(|p| p.id == *id));
            let next = position.map_or(0, |i| (i + 1) % list.len());
            core.state.manual_preset = Some(list[next].id.clone());
            core.state.paused = false;
            core.mark(now, |d| d.state = true);
            core.push_snapshot_later();
            Ok(())
        })
    }

    /// Cambia de modo.
    pub fn set_mode(&self, mode: Mode) -> Result<(), EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            if core.state.mode != mode {
                core.state.mode = mode;
                core.mark(now, |d| d.state = true);
                core.push_snapshot_later();
            }
            Ok(())
        })
    }

    /// Sustituye la configuración (se sanea). Devuelve lo que se corrigió.
    pub fn config_update(&self, mut config: Config) -> Result<Vec<String>, EngineError> {
        self.inner.run(Priority::Interactive, |core, now| {
            let notices = config.sanitize();
            if config.process_rules != core.config.process_rules {
                core.processes.reset();
                core.next_poll = None;
            }
            if core.config != config {
                core.config = config;
                core.mark(now, |d| d.config = true);
                core.push_snapshot_later();
            }
            Ok(notices)
        })
    }

    /// Guarda la geometría de la ventana (sin emitir nada).
    pub fn set_window_geometry(&self, geometry: WindowGeometry) {
        let now = self.inner.now();
        let mut core = self.inner.lock();
        if core.state.window != Some(geometry) {
            core.state.window = Some(geometry);
            core.mark(now, |d| d.state = true);
        }
        drop(core);
        self.inner.wake.notify_one();
    }

    /// Guarda ya lo pendiente (antes de salir).
    pub fn flush(&self) {
        let now = self.inner.now();
        self.inner.save(now);
    }

    /// Aviso de error para mostrar en la UI (p. ej. un atajo que no se pudo registrar).
    pub fn notify(&self, level: ToastLevel, message: &str, key: Option<&str>) {
        let events = {
            let mut core = self.inner.lock();
            core.toast(level, message, key);
            core.finish(&self.inner.deps.store)
        };
        self.inner.deliver(events);
    }
}

#[cfg(test)]
mod tests;
