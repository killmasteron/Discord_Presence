//! Configuración del usuario (`config.json`) y estado de ejecución (`state.json`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::discord::{ApplicationId, LimiterConfig};
use crate::preset::PresetId;

/// Idioma de la interfaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Locale {
    /// El del sistema (español si no se reconoce).
    #[default]
    System,
    /// Español.
    Es,
    /// Inglés.
    En,
}

/// Tema de color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Theme {
    /// Oscuro (por defecto).
    #[default]
    Dark,
    /// Claro.
    Light,
    /// Seguir al sistema.
    System,
}

/// Orden de la rotación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RotationOrder {
    /// En el orden de la lista.
    #[default]
    Sequential,
    /// Aleatorio, sin repetir el anterior.
    Random,
}

/// Rotación de presets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Rotation {
    /// ¿Activa en modo automático?
    pub enabled: bool,
    /// Presets que rotan.
    pub presets: Vec<PresetId>,
    /// Segundos entre cambios (mínimo [`Rotation::MIN_INTERVAL_SECS`]).
    pub interval_secs: u32,
    /// Orden.
    pub order: RotationOrder,
}

impl Rotation {
    /// Intervalo mínimo de rotación (D-008: nunca por debajo de 30 s).
    pub const MIN_INTERVAL_SECS: u32 = 30;
    /// Intervalo máximo (24 h).
    pub const MAX_INTERVAL_SECS: u32 = 86_400;
}

impl Default for Rotation {
    fn default() -> Self {
        Self {
            enabled: false,
            presets: Vec::new(),
            interval_secs: 300,
            order: RotationOrder::Sequential,
        }
    }
}

/// Regla de horario: activar un preset ciertos días entre dos horas locales.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ScheduleRule {
    /// Identificador de la regla.
    pub id: String,
    /// ¿Activa?
    pub enabled: bool,
    /// Preset que se activa.
    pub preset: PresetId,
    /// Días ISO (1 = lunes … 7 = domingo) en que **empieza** la franja.
    pub days: Vec<u8>,
    /// Minuto del día de inicio (0–1439).
    pub start_minute: u16,
    /// Minuto del día de fin (0–1439); si es menor que el inicio, cruza la medianoche.
    pub end_minute: u16,
}

/// Regla por proceso: si se ejecuta `exe`, activar un preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProcessRule {
    /// Identificador de la regla.
    pub id: String,
    /// ¿Activa?
    pub enabled: bool,
    /// Nombre del ejecutable (`Code.exe`), sin distinguir mayúsculas.
    pub exe: String,
    /// Preset que se activa.
    pub preset: PresetId,
}

/// Atajos globales (formato del plugin de Tauri, p. ej. `Ctrl+Alt+P`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Shortcuts {
    /// Activar o pausar la presencia.
    pub toggle: Option<String>,
    /// Siguiente preset (de la rotación o de los favoritos).
    pub next: Option<String>,
}

// `skip_serializing_if` recibe la referencia.
#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_true(value: &bool) -> bool {
    *value
}

/// Configuración del usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[allow(clippy::struct_excessive_bools)] // ajustes independientes: cada uno es un interruptor
pub struct Config {
    /// Versión del esquema.
    pub schema: u32,
    /// Idioma.
    pub locale: Locale,
    /// Tema.
    pub theme: Theme,
    /// Color de acento (`#rrggbb`).
    pub accent: String,
    /// Application ID global (si un preset no trae el suyo).
    pub app_id: Option<String>,
    /// Cerrar la ventana la manda a la bandeja (si no, sale).
    pub close_to_tray: bool,
    /// Mostrar el avatar de Discord en la vista previa (descarga de la CDN; D-014).
    pub show_avatar: bool,
    /// Cargar en la vista previa las imágenes por URL `https://` (las descarga de su
    /// servidor; D-058). Activo por defecto y solo se escribe si está desactivado: así los
    /// archivos del esquema 1 se leen y se guardan sin cambios.
    /// Como `true` no se escribe, la UI lo recibe opcional (ausente = activo).
    #[serde(skip_serializing_if = "is_true")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub show_images: bool,
    /// Onboarding completado.
    pub onboarding_done: bool,
    /// Rotación.
    pub rotation: Rotation,
    /// Horarios.
    pub schedules: Vec<ScheduleRule>,
    /// Reglas por proceso.
    pub process_rules: Vec<ProcessRule>,
    /// Segundos entre lecturas de procesos.
    pub process_poll_secs: u32,
    /// Atajos globales.
    pub shortcuts: Shortcuts,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema: Self::SCHEMA,
            locale: Locale::System,
            theme: Theme::Dark,
            accent: Self::DEFAULT_ACCENT.to_owned(),
            app_id: None,
            close_to_tray: true,
            show_avatar: false,
            show_images: true,
            onboarding_done: false,
            rotation: Rotation::default(),
            schedules: Vec::new(),
            process_rules: Vec::new(),
            process_poll_secs: 5,
            shortcuts: Shortcuts::default(),
        }
    }
}

/// Máximo de reglas de horario o de proceso.
pub const RULES_MAX: usize = 100;

impl Config {
    /// Versión actual del esquema de `config.json`.
    pub const SCHEMA: u32 = 1;
    /// Acento por defecto.
    pub const DEFAULT_ACCENT: &'static str = "#7c6cff";
    /// Lectura de procesos: mínimo y máximo en segundos.
    pub const PROCESS_POLL_RANGE: std::ops::RangeInclusive<u32> = 2..=60;

    /// Application ID global ya validado.
    pub fn app_id(&self) -> Option<ApplicationId> {
        self.app_id
            .as_deref()
            .and_then(|id| ApplicationId::parse(id).ok())
    }

    /// Lleva los valores a rangos válidos (archivo editado a mano o importado). Devuelve
    /// avisos legibles de lo que se corrigió.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut notices = Vec::new();
        if !is_hex_color(&self.accent) {
            Self::DEFAULT_ACCENT.clone_into(&mut self.accent);
            notices.push("color de acento no válido: se usa el predeterminado".to_owned());
        }
        if self
            .app_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty() && ApplicationId::parse(id).is_err())
        {
            self.app_id = None;
            notices.push("Application ID global no válido: se ha quitado".to_owned());
        }
        let interval = self
            .rotation
            .interval_secs
            .clamp(Rotation::MIN_INTERVAL_SECS, Rotation::MAX_INTERVAL_SECS);
        if interval != self.rotation.interval_secs {
            self.rotation.interval_secs = interval;
            notices.push(format!("intervalo de rotación ajustado a {interval} s"));
        }
        self.process_poll_secs = self.process_poll_secs.clamp(
            *Self::PROCESS_POLL_RANGE.start(),
            *Self::PROCESS_POLL_RANGE.end(),
        );
        self.schedules.truncate(RULES_MAX);
        self.process_rules.truncate(RULES_MAX);
        for rule in &mut self.schedules {
            rule.days.retain(|d| (1..=7).contains(d));
            rule.days.sort_unstable();
            rule.days.dedup();
            rule.start_minute = rule.start_minute.min(1439);
            rule.end_minute = rule.end_minute.min(1439);
        }
        self.process_rules
            .retain(|r| !r.exe.trim().is_empty() && r.exe.len() <= 260);
        notices
    }

    /// El intervalo de rotación nunca deja que la rotación supere al limitador.
    pub fn rotation_interval(&self) -> std::time::Duration {
        let floor = LimiterConfig::default().background_spacing();
        std::time::Duration::from_secs(u64::from(
            self.rotation.interval_secs.max(Rotation::MIN_INTERVAL_SECS),
        ))
        .max(floor)
    }
}

/// `#rrggbb`.
pub fn is_hex_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Modo de activación (D-013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Mode {
    /// Lo que el usuario activó.
    #[default]
    Manual,
    /// Proceso > horario > rotación.
    Automatic,
}

/// Geometría de la ventana (D-022).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct WindowGeometry {
    /// Posición x (píxeles físicos).
    pub x: i32,
    /// Posición y.
    pub y: i32,
    /// Ancho.
    pub width: u32,
    /// Alto.
    pub height: u32,
    /// Maximizada.
    pub maximized: bool,
}

/// Estado de ejecución que sobrevive a reinicios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct State {
    /// Versión del esquema.
    pub schema: u32,
    /// Modo.
    pub mode: Mode,
    /// Preset activado a mano (modo manual).
    pub manual_preset: Option<PresetId>,
    /// Presencia en pausa.
    pub paused: bool,
    /// Inicio guardado de los presets con tiempo persistente (ms Unix).
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub persistent_starts: BTreeMap<String, u64>,
    /// Contador `{counter}` de cada preset (activaciones).
    #[cfg_attr(feature = "ts", ts(type = "Record<string, number>"))]
    pub counters: BTreeMap<String, u64>,
    /// Geometría de la ventana.
    pub window: Option<WindowGeometry>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            schema: Self::SCHEMA,
            mode: Mode::Manual,
            manual_preset: None,
            paused: false,
            persistent_starts: BTreeMap::new(),
            counters: BTreeMap::new(),
            window: None,
        }
    }
}

impl State {
    /// Versión actual del esquema de `state.json`.
    pub const SCHEMA: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let c = Config::default();
        assert_eq!(c.theme, Theme::Dark);
        assert!(c.close_to_tray && !c.show_avatar && c.show_images && !c.onboarding_done);
        assert!(!c.rotation.enabled);
        assert_eq!(c.app_id(), None);
        let s = State::default();
        assert_eq!(s.mode, Mode::Manual);
        assert!(s.manual_preset.is_none() && !s.paused);
    }

    #[test]
    fn show_images_is_written_only_when_off() {
        let on = serde_json::to_value(Config::default()).unwrap();
        assert!(on.get("showImages").is_none());
        let off = Config {
            show_images: false,
            ..Config::default()
        };
        let json = serde_json::to_string(&off).unwrap();
        assert!(json.contains("\"showImages\":false"));
        assert_eq!(serde_json::from_str::<Config>(&json).unwrap(), off);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let c: Config = serde_json::from_str(r#"{"schema":1,"theme":"light"}"#).unwrap();
        assert_eq!(c.theme, Theme::Light);
        assert_eq!(c.accent, Config::DEFAULT_ACCENT);
        let s: State = serde_json::from_str(r#"{"schema":1}"#).unwrap();
        assert_eq!(s, State::default());
        assert!(serde_json::from_str::<Config>(r#"{"schema":1,"nope":1}"#).is_err());
    }

    #[test]
    fn sanitize_clamps_and_reports() {
        let mut c = Config {
            accent: "rojo".into(),
            app_id: Some("12".into()),
            process_poll_secs: 0,
            ..Config::default()
        };
        c.rotation.interval_secs = 1;
        c.schedules.push(ScheduleRule {
            id: "s".into(),
            enabled: true,
            preset: PresetId::try_from("p_1".to_owned()).unwrap(),
            days: vec![0, 3, 3, 9, 1],
            start_minute: 5000,
            end_minute: 60,
        });
        c.process_rules.push(ProcessRule {
            id: "r".into(),
            enabled: true,
            exe: " ".into(),
            preset: PresetId::try_from("p_1".to_owned()).unwrap(),
        });
        let notices = c.sanitize();
        assert_eq!(notices.len(), 3);
        assert_eq!(c.accent, Config::DEFAULT_ACCENT);
        assert_eq!(c.app_id, None);
        assert_eq!(c.rotation.interval_secs, Rotation::MIN_INTERVAL_SECS);
        assert_eq!(c.process_poll_secs, 2);
        assert_eq!(c.schedules[0].days, vec![1, 3]);
        assert_eq!(c.schedules[0].start_minute, 1439);
        assert_eq!(c.process_rules, Vec::new());
        assert!(c.sanitize().is_empty(), "idempotente");
    }

    #[test]
    fn rotation_never_outpaces_the_limiter() {
        let mut c = Config::default();
        c.rotation.interval_secs = 1;
        assert_eq!(c.rotation_interval(), std::time::Duration::from_secs(30));
        c.rotation.interval_secs = 600;
        assert_eq!(c.rotation_interval(), std::time::Duration::from_secs(600));
        assert!(is_hex_color("#a1B2c3") && !is_hex_color("#12345"));
    }
}
