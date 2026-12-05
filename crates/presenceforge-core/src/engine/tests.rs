//! Motor completo con tiempo de tokio pausado, sin Discord ni procesos reales.

use std::sync::Mutex;

use super::*;
use crate::config::{ProcessRule, Rotation, RotationOrder, ScheduleRule};
use crate::discord::ApplicationId;
use crate::preset::Field;
use crate::store::DataDir;
use crate::time::FixedOffset;

/// 2026-12-05 14:37:12 UTC (sábado).
const START: i64 = 1_796_481_432_000;
const APP: &str = "1234567890123456789";

#[derive(Debug)]
struct TestClock {
    base: tokio::time::Instant,
}

impl Clock for TestClock {
    fn now_ms(&self) -> i64 {
        START + i64::try_from(self.base.elapsed().as_millis()).unwrap()
    }
}

#[derive(Debug, Default)]
struct Recorder {
    desired: Mutex<Vec<Desired>>,
    events: Mutex<Vec<EngineEvent>>,
}

impl PresenceSink for Recorder {
    fn set_desired(&self, desired: Desired) {
        self.desired.lock().unwrap().push(desired);
    }
}

impl EventSink for Recorder {
    fn emit(&self, event: EngineEvent) {
        self.events.lock().unwrap().push(event);
    }
}

impl Recorder {
    fn last(&self) -> Desired {
        self.desired.lock().unwrap().last().cloned().unwrap()
    }

    fn sends(&self) -> usize {
        self.desired.lock().unwrap().len()
    }

    /// Texto de `details` de lo último deseado.
    fn details(&self) -> Option<String> {
        self.last()
            .activity
            .and_then(|a| a.activity().details.as_ref().map(|d| d.text.clone()))
    }

    fn toasts(&self) -> Vec<Toast> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                EngineEvent::Toast(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }
}

#[derive(Debug, Default)]
struct FakeProcesses(Mutex<HashSet<String>>);

impl FakeProcesses {
    fn set(&self, names: &[&str]) {
        *self.0.lock().unwrap() = names.iter().map(|n| automation::exe_key(n)).collect();
    }
}

impl ProcessLister for FakeProcesses {
    fn running(&self) -> io::Result<HashSet<String>> {
        Ok(self.0.lock().unwrap().clone())
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    rec: Arc<Recorder>,
    procs: Arc<FakeProcesses>,
    status: watch::Sender<ClientStatus>,
    engine: Option<Engine>,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let (status, _) = watch::channel(ClientStatus::default());
        let mut rig = Self {
            _dir: dir,
            root,
            rec: Arc::new(Recorder::default()),
            procs: Arc::new(FakeProcesses::default()),
            status,
            engine: None,
        };
        rig.start();
        rig
    }

    fn start(&mut self) {
        let store = Store::open(DataDir::at(&self.root)).unwrap();
        let deps = EngineDeps {
            store,
            clock: Arc::new(TestClock {
                base: tokio::time::Instant::now(),
            }),
            offset: Arc::new(FixedOffset(60)),
            presence: self.rec.clone(),
            status: self.status.subscribe(),
            events: self.rec.clone(),
            processes: self.procs.clone(),
            seed: 7,
            system_lang: Lang::Es,
        };
        self.engine = Some(Engine::start(deps).unwrap());
    }

    fn h(&self) -> EngineHandle {
        self.engine.as_ref().unwrap().handle()
    }

    async fn restart(&mut self) {
        self.engine.take().unwrap().shutdown().await;
        self.rec.desired.lock().unwrap().clear();
        self.rec.events.lock().unwrap().clear();
        self.start();
    }

    fn id(&self, title: &str) -> PresetId {
        self.h()
            .snapshot()
            .presets
            .into_iter()
            .find(|p| p.preset.title == title)
            .unwrap()
            .preset
            .id
    }

    fn with_config(&self, f: impl FnOnce(&mut Config)) {
        let mut config = self.h().snapshot().config;
        f(&mut config);
        self.h().config_update(config).unwrap();
    }

    fn user_preset(&self, title: &str, details: &str) -> PresetId {
        let mut preset = self.h().snapshot().presets.first().unwrap().preset.clone();
        preset.title = title.into();
        preset.activity.details = Field::on(details.into());
        preset.activity.buttons.clear();
        self.h().preset_create(preset).unwrap()
    }
}

async fn advance(ms: u64) {
    tokio::time::sleep(Duration::from_millis(ms)).await;
    // Deja correr al bucle tras despertar.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn first_start_creates_builtins_and_saves_them() {
    let rig = Rig::new();
    let snap = rig.h().snapshot();
    assert_eq!(snap.presets.len(), crate::builtin::builtins().len());
    assert_eq!(snap.state.mode, Mode::Manual);
    // Sin Application ID ni preset: no se conecta.
    let first = rig.rec.last();
    assert!(first.client_id.is_none() && first.activity.is_none());
    assert!(!rig.root.join("presets.json").exists());
    advance(500).await;
    for file in ["config.json", "presets.json", "state.json"] {
        assert!(rig.root.join(file).exists(), "{file}");
    }
}

#[tokio::test(start_paused = true)]
async fn activating_a_preset_sends_it_with_the_global_app_id() {
    let rig = Rig::new();
    rig.with_config(|c| c.app_id = Some(APP.into()));
    assert_eq!(
        rig.rec.last().client_id,
        Some(ApplicationId::parse(APP).unwrap())
    );
    let claude = rig.id("Claude Code");
    rig.h().activate(&claude).unwrap();
    let last = rig.rec.last();
    assert_eq!(last.priority, Priority::Interactive);
    let activity = last.activity.unwrap();
    assert_eq!(activity.activity().name.as_deref(), Some("Claude Code"));
    // Tiempo desde la activación.
    assert_eq!(
        activity.activity().timestamps.unwrap().start,
        Some(u64::try_from(START).unwrap())
    );
    let status = rig.h().status();
    let effective = status.effective.unwrap();
    assert_eq!(
        (effective.id, effective.source),
        (claude.clone(), Source::Manual)
    );
    assert_eq!(rig.h().snapshot().state.counters[claude.as_str()], 1);
    // Activar el mismo no reenvía si nada cambia… salvo el tiempo, que se reinicia.
    advance(5_000).await;
    rig.h().activate(&claude).unwrap();
    assert_eq!(
        rig.rec
            .last()
            .activity
            .unwrap()
            .activity()
            .timestamps
            .unwrap()
            .start,
        Some(u64::try_from(START + 5_000).unwrap())
    );
    // Pausa limpia; reanudar vuelve.
    rig.h().set_paused(true).unwrap();
    assert!(rig.rec.last().activity.is_none());
    assert!(rig.rec.last().client_id.is_some(), "sigue conectado");
    rig.h().set_paused(false).unwrap();
    assert!(rig.rec.last().activity.is_some());
    rig.h().deactivate().unwrap();
    assert!(rig.rec.last().activity.is_none());
}

#[tokio::test(start_paused = true)]
async fn per_preset_app_id_wins() {
    let rig = Rig::new();
    rig.with_config(|c| c.app_id = Some(APP.into()));
    let id = rig.user_preset("Propio", "Con su ID");
    let mut preset = rig
        .h()
        .snapshot()
        .presets
        .into_iter()
        .find(|p| p.preset.id == id)
        .unwrap()
        .preset;
    preset.app_id = Some("9876543210987654321".into());
    rig.h().preset_update(preset, None).unwrap();
    rig.h().activate(&id).unwrap();
    assert_eq!(
        rig.rec.last().client_id,
        Some(ApplicationId::parse("9876543210987654321").unwrap())
    );
}

#[tokio::test(start_paused = true)]
async fn templates_refresh_on_the_minute_in_background() {
    let rig = Rig::new();
    let id = rig.user_preset("Reloj", "Son las {time}");
    rig.h().activate(&id).unwrap();
    // 14:37:12 UTC con +60 min → 15:37.
    assert_eq!(rig.rec.details().as_deref(), Some("Son las 15:37"));
    let before = rig.rec.sends();
    advance(47_000).await; // 14:37:59
    assert_eq!(rig.rec.sends(), before);
    advance(1_100).await; // 14:38:00.1
    assert_eq!(rig.rec.details().as_deref(), Some("Son las 15:38"));
    assert_eq!(rig.rec.last().priority, Priority::Background);
}

#[tokio::test(start_paused = true)]
async fn progress_with_repeat_sends_each_lap_in_background() {
    let rig = Rig::new();
    let id = rig.user_preset("Canción", "Sonando");
    let mut preset = rig
        .h()
        .snapshot()
        .presets
        .into_iter()
        .find(|p| p.preset.id == id)
        .unwrap()
        .preset;
    preset.activity.time = TimeMode::Progress {
        seconds: 30,
        position_secs: 0,
        repeat: true,
    };
    rig.h().preset_update(preset, None).unwrap();
    rig.h().activate(&id).unwrap();
    let ends = |rig: &Rig| {
        let a = rig.rec.last().activity.unwrap();
        let ts = a.activity().timestamps.unwrap();
        (ts.start.unwrap(), ts.end.unwrap())
    };
    let (start, end) = ends(&rig);
    assert_eq!(end - start, 30_000);
    let before = rig.rec.sends();
    advance(29_000).await;
    assert_eq!(rig.rec.sends(), before);
    advance(1_100).await;
    assert_eq!(rig.rec.sends(), before + 1);
    assert_eq!(ends(&rig), (end, end + 30_000));
    assert_eq!(rig.rec.last().priority, Priority::Background);
}

#[tokio::test(start_paused = true)]
async fn rotation_advances_and_survives_without_a_window() {
    let rig = Rig::new();
    let a = rig.user_preset("A", "Primero");
    let b = rig.user_preset("B", "Segundo");
    rig.with_config(|c| {
        c.rotation = Rotation {
            enabled: true,
            presets: vec![a.clone(), b.clone()],
            interval_secs: 60,
            order: RotationOrder::Sequential,
        };
    });
    rig.h().set_mode(Mode::Automatic).unwrap();
    assert_eq!(rig.rec.details().as_deref(), Some("Primero"));
    assert_eq!(rig.h().status().effective.unwrap().source, Source::Rotation);
    advance(60_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Segundo"));
    advance(60_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Primero"));
    // «Siguiente» adelanta.
    rig.h().next_preset().unwrap();
    assert_eq!(rig.rec.details().as_deref(), Some("Segundo"));
    // Borrar el actual pasa al otro.
    rig.h().preset_delete(&b).unwrap();
    assert_eq!(rig.rec.details().as_deref(), Some("Primero"));
}

#[tokio::test(start_paused = true)]
async fn process_beats_schedule_beats_rotation_with_debounce() {
    let rig = Rig::new();
    let rot = rig.user_preset("Rot", "Rotación");
    let sched = rig.user_preset("Horario", "Horario");
    let game = rig.user_preset("Juego", "Jugando");
    rig.with_config(|c| {
        c.rotation = Rotation {
            enabled: true,
            presets: vec![rot.clone()],
            interval_secs: 300,
            order: RotationOrder::Sequential,
        };
        // Sábado de 15:40 a 16:00 locales (14:40–15:00 UTC).
        c.schedules = vec![ScheduleRule {
            id: "s".into(),
            enabled: true,
            preset: sched.clone(),
            days: vec![6],
            start_minute: 15 * 60 + 40,
            end_minute: 16 * 60,
        }];
        c.process_rules = vec![ProcessRule {
            id: "p".into(),
            enabled: true,
            exe: "GTA6.exe".into(),
            preset: game.clone(),
        }];
        c.process_poll_secs = 5;
    });
    rig.h().set_mode(Mode::Automatic).unwrap();
    assert_eq!(rig.rec.details().as_deref(), Some("Rotación"));

    // A las 14:40 UTC empieza el horario.
    advance(168_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Horario"));
    assert_eq!(rig.h().status().effective.unwrap().source, Source::Schedule);

    // El juego arranca: hace falta verlo en dos lecturas (≤ 10 s).
    rig.procs.set(&["gta6.exe"]);
    advance(5_000).await;
    advance(5_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Jugando"));
    assert_eq!(rig.h().status().effective.unwrap().source, Source::Process);

    // Un parpadeo de una sola lectura no cambia nada.
    rig.procs.set(&[]);
    advance(5_000).await;
    rig.procs.set(&["GTA6.EXE"]);
    advance(5_000).await;
    advance(5_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Jugando"));

    // Se cierra de verdad: vuelve el horario.
    rig.procs.set(&[]);
    advance(10_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Horario"));

    // A las 15:00 UTC (16:00 locales) acaba el horario: vuelve la rotación.
    advance(20 * 60_000).await;
    assert_eq!(rig.rec.details().as_deref(), Some("Rotación"));

    // En modo Manual la automatización no actúa.
    rig.h().set_mode(Mode::Manual).unwrap();
    assert!(rig.rec.last().activity.is_none());
}

#[tokio::test(start_paused = true)]
async fn invalid_presets_are_reported_and_never_sent() {
    let rig = Rig::new();
    let id = rig.user_preset("Corto", "x");
    rig.h().activate(&id).unwrap();
    assert!(rig.rec.last().activity.is_none());
    let effective = rig.h().status().effective.unwrap();
    assert_eq!(effective.errors.len(), 1);
    assert_eq!(effective.errors[0].field, "details");
    assert_eq!(effective.errors[0].code, "tooShort");
}

#[tokio::test(start_paused = true)]
async fn undo_redo_and_snapshots() {
    let rig = Rig::new();
    let id = rig.user_preset("Borrable", "Texto");
    let count = rig.h().snapshot().presets.len();
    rig.h().preset_delete(&id).unwrap();
    assert_eq!(rig.h().snapshot().presets.len(), count - 1);
    assert!(rig.h().undo().unwrap());
    assert_eq!(rig.h().snapshot().presets.len(), count);
    assert!(rig.h().redo().unwrap());
    assert_eq!(rig.h().snapshot().presets.len(), count - 1);
    assert!(!rig.h().redo().unwrap());

    // Ediciones seguidas del mismo campo: un solo paso.
    let keep = rig.user_preset("Editable", "a");
    for (i, text) in ["ab", "abc", "abcd"].into_iter().enumerate() {
        let mut p = rig
            .h()
            .snapshot()
            .presets
            .into_iter()
            .find(|p| p.preset.id == keep)
            .unwrap()
            .preset;
        p.activity.details = Field::on(text.into());
        rig.h().preset_update(p, Some("details")).unwrap();
        advance(200 * u64::try_from(i).unwrap()).await;
    }
    rig.h().undo().unwrap();
    let p = rig
        .h()
        .snapshot()
        .presets
        .into_iter()
        .find(|p| p.preset.id == keep)
        .unwrap();
    assert_eq!(p.preset.activity.details.value, "a");

    // Cada orden que cambia documentos emite una instantánea.
    assert!(
        rig.rec
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, EngineEvent::Snapshot(_)))
    );
}

#[tokio::test(start_paused = true)]
async fn import_export_round_trip() {
    let rig = Rig::new();
    let text = rig.h().export(&[], false).unwrap();
    let before = rig.h().snapshot().presets.len();
    let ids = rig.h().import(text.as_bytes()).unwrap();
    assert_eq!(ids.len(), before);
    assert_eq!(rig.h().snapshot().presets.len(), before * 2);
    assert!(rig.h().import(b"basura").is_err());
    assert!(rig.h().undo().unwrap());
    assert_eq!(rig.h().snapshot().presets.len(), before);
    let missing = PresetId::try_from("p_no".to_owned()).unwrap();
    assert!(rig.h().export(&[missing], false).is_err());
}

#[tokio::test(start_paused = true)]
async fn state_survives_restarts() {
    let mut rig = Rig::new();
    let id = rig.user_preset("Persistente", "Texto");
    let mut p = rig
        .h()
        .snapshot()
        .presets
        .into_iter()
        .find(|p| p.preset.id == id)
        .unwrap()
        .preset;
    p.activity.time = TimeMode::Persistent;
    rig.h().preset_update(p, None).unwrap();
    rig.h().activate(&id).unwrap();
    let start = rig
        .rec
        .last()
        .activity
        .unwrap()
        .activity()
        .timestamps
        .unwrap()
        .start;
    advance(10_000).await;
    rig.restart().await;
    // Se reactiva solo, con el mismo inicio persistente y el contador incrementado.
    let again = rig
        .rec
        .last()
        .activity
        .unwrap()
        .activity()
        .timestamps
        .unwrap()
        .start;
    assert_eq!(again, start);
    assert_eq!(rig.h().snapshot().state.counters[id.as_str()], 2);
    assert_eq!(rig.h().snapshot().state.manual_preset, Some(id));
}

#[tokio::test(start_paused = true)]
async fn corrupt_files_are_recovered_with_a_toast() {
    let mut rig = Rig::new();
    rig.with_config(|c| c.show_avatar = true);
    rig.restart().await; // guarda y crea `.bak` en el siguiente guardado
    rig.with_config(|c| c.onboarding_done = true);
    rig.engine.as_ref().unwrap().handle().flush();
    std::fs::write(rig.root.join("config.json"), b"{ roto").unwrap();
    rig.restart().await;
    let toasts = rig.rec.toasts();
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert_eq!(toasts[0].code.as_deref(), Some("loadRecovered"));
    assert!(rig.h().snapshot().config.show_avatar);
}

#[tokio::test(start_paused = true)]
async fn without_valid_copies_the_toast_says_defaults_not_recovered() {
    let mut rig = Rig::new();
    rig.restart().await;
    std::fs::write(rig.root.join("config.json"), b"{ roto").unwrap();
    for entry in std::fs::read_dir(rig.root.join("backups")).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let _ = std::fs::remove_file(rig.root.join("config.json.bak"));
    rig.restart().await;
    let toasts = rig.rec.toasts();
    assert_eq!(toasts.len(), 1, "{toasts:?}");
    assert_eq!(toasts[0].code.as_deref(), Some("loadDefaults"));
    assert_eq!(toasts[0].level, ToastLevel::Error);
}

#[tokio::test(start_paused = true)]
async fn client_status_reaches_the_ui() {
    let rig = Rig::new();
    let status = ClientStatus {
        state: crate::discord::ClientState::PresenceActive { pipe: 0 },
        ..ClientStatus::default()
    };
    rig.status.send(status).unwrap();
    advance(10).await;
    let events = rig.rec.events.lock().unwrap().clone();
    assert!(events.iter().any(|e| matches!(
        e,
        EngineEvent::Status(StatusView {
            connection: view::ConnectionView::PresenceActive,
            ..
        })
    )));
    assert!(rig.h().tray_model().active);
}

#[tokio::test(start_paused = true)]
async fn preview_renders_without_saving() {
    let rig = Rig::new();
    let claude = rig.h().snapshot().presets[0].preset.clone();
    let mut template = claude.activity.clone();
    template.details = Field::on("Vista {preset}".into());
    let preview = rig.h().preview(Some(&claude.id), "Previa", &template);
    assert!(preview.valid);
    assert_eq!(preview.activity.details.unwrap().text, "Vista Previa");
    assert!(preview.payload.contains("\"details\":\"Vista Previa\""));
    template.details = Field::on("x".into());
    let preview = rig.h().preview(None, "Mala", &template);
    assert!(!preview.valid && preview.payload.is_empty());
    assert!(
        preview
            .issues
            .iter()
            .any(|i| i.error && i.code == "tooShort")
    );
    // No cambió nada guardado.
    assert_eq!(rig.h().snapshot().presets[0].preset, claude);
}

#[tokio::test(start_paused = true)]
async fn tray_model_lists_favorites_and_recents() {
    let rig = Rig::new();
    let a = rig.user_preset("Fav", "Texto");
    let b = rig.user_preset("Reciente", "Texto");
    rig.h().preset_set_favorite(&a, true).unwrap();
    rig.h().activate(&b).unwrap();
    rig.h().activate(&a).unwrap();
    let tray = rig.h().tray_model();
    assert!(tray.favorites.iter().any(|(id, _)| *id == a));
    assert_eq!(tray.recent, vec![(b, "Reciente".to_owned())]);
    assert_eq!(tray.effective_title.as_deref(), Some("Fav"));
    assert!(rig.h().toggle_pause().unwrap());
    assert!(rig.h().tray_model().paused);
}
