//! Store: carpeta de datos, documentos JSON versionados, escritura atómica, copias de
//! seguridad, recuperación de archivos dañados, `.pfpreset` y deshacer
//! (`docs/ARCHITECTURE.md` §6).
//!
//! Cada archivo lleva `"schema": N`. Al leer se aplican las migraciones `N → actual`
//! sobre `serde_json::Value` (funciones puras) y después se deserializa con un esquema
//! estricto. Si algo falla, el archivo se aparta (`*.corrupt-<fecha>` o
//! `*.newer-<fecha>`, nunca se borra) y se recupera de `*.bak`, de la copia diaria más
//! reciente o, en último caso, de los valores por defecto, con un aviso.

pub mod atomic;
pub mod history;
pub mod pfpreset;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use thiserror::Error;

use crate::config::{Config, State};
use crate::library::PresetsDoc;
use crate::time::utc_date_stamp;

/// Nombre de la carpeta en `%APPDATA%`.
pub const APP_FOLDER: &str = "PresenceForge";
/// Carpeta de datos portable junto al exe.
pub const PORTABLE_DIR: &str = "data";
/// Archivo que activa el modo portable aunque no exista `data/`.
pub const PORTABLE_FLAG: &str = "portable.flag";
/// Subcarpeta de copias diarias.
pub const BACKUPS_DIR: &str = "backups";
/// Copias diarias que se conservan por archivo.
pub const BACKUPS_KEPT: usize = 10;
/// Tamaño máximo que se acepta leer de un documento.
pub const MAX_DOCUMENT_BYTES: u64 = 8 * 1024 * 1024;

/// Carpeta de datos resuelta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    /// Raíz (`<exe>/data` o `%APPDATA%\PresenceForge`).
    pub root: PathBuf,
    /// ¿Modo portable?
    pub portable: bool,
}

impl DataDir {
    /// Decide la carpeta (§7 de la especificación): portable si junto al exe existe
    /// `data/` o `portable.flag`; si no, `%APPDATA%\PresenceForge`.
    pub fn resolve(exe_dir: &Path, appdata: Option<&Path>) -> Result<Self, StoreError> {
        let portable_root = exe_dir.join(PORTABLE_DIR);
        if portable_root.is_dir() || exe_dir.join(PORTABLE_FLAG).is_file() {
            return Ok(Self {
                root: portable_root,
                portable: true,
            });
        }
        let appdata = appdata.ok_or(StoreError::NoAppData)?;
        Ok(Self {
            root: appdata.join(APP_FOLDER),
            portable: false,
        })
    }

    /// Carpeta explícita (pruebas, E2E).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            portable: false,
        }
    }

    /// Carpeta de logs.
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
}

/// Error del store.
#[derive(Debug, Error)]
pub enum StoreError {
    /// No hay `%APPDATA%`.
    #[error("no se encontró la carpeta %APPDATA%")]
    NoAppData,
    /// Error de disco.
    #[error("error de disco: {0}")]
    Io(#[from] io::Error),
    /// No se pudo serializar.
    #[error("no se pudo guardar: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Por qué no se pudo leer un documento.
#[derive(Debug, Error)]
pub enum LoadError {
    /// Error de disco.
    #[error("error de disco: {0}")]
    Io(#[from] io::Error),
    /// Archivo enorme.
    #[error("el archivo es demasiado grande")]
    TooLarge,
    /// No es JSON.
    #[error("JSON no válido: {0}")]
    Json(serde_json::Error),
    /// Sin versión.
    #[error("falta el campo «schema»")]
    MissingSchema,
    /// Versión más nueva que la de esta app.
    #[error("creado por una versión más nueva (esquema {0})")]
    Newer(u64),
    /// Migración fallida.
    #[error("no se pudo migrar: {0}")]
    Migration(String),
    /// Estructura incorrecta.
    #[error("estructura incorrecta: {0}")]
    Shape(serde_json::Error),
}

/// Migración de un esquema al siguiente.
pub type Migration = fn(Value) -> Result<Value, String>;

/// Documento persistido en la carpeta de datos.
pub trait Document: Serialize + DeserializeOwned + Default {
    /// Nombre del archivo.
    const FILE: &'static str;
    /// Versión actual del esquema.
    const SCHEMA: u32;

    /// `MIGRATIONS[i]` lleva del esquema `i + 1` al `i + 2`.
    fn migrations() -> &'static [Migration] {
        &[]
    }
}

impl Document for Config {
    const FILE: &'static str = "config.json";
    const SCHEMA: u32 = Config::SCHEMA;
}

impl Document for State {
    const FILE: &'static str = "state.json";
    const SCHEMA: u32 = State::SCHEMA;
}

impl Document for PresetsDoc {
    const FILE: &'static str = "presets.json";
    const SCHEMA: u32 = PresetsDoc::SCHEMA;
}

/// Lleva un documento de su esquema al actual y lo deserializa.
pub fn migrate<T: Document>(mut value: Value) -> Result<T, LoadError> {
    let found = value
        .get("schema")
        .and_then(Value::as_u64)
        .filter(|&n| n >= 1)
        .ok_or(LoadError::MissingSchema)?;
    let current = u64::from(T::SCHEMA);
    if found > current {
        return Err(LoadError::Newer(found));
    }
    let migrations = T::migrations();
    for version in found..current {
        let step = usize::try_from(version - 1)
            .ok()
            .and_then(|i| migrations.get(i))
            .ok_or_else(|| LoadError::Migration(format!("falta la migración {version}")))?;
        value = step(value).map_err(LoadError::Migration)?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("schema".into(), Value::from(version + 1));
        }
    }
    serde_json::from_value(value).map_err(LoadError::Shape)
}

/// De dónde salió un documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum LoadSource {
    /// Del archivo principal.
    Primary,
    /// No existía: valores por defecto (primera vez).
    Fresh,
    /// Recuperado de `*.bak`.
    Backup,
    /// Recuperado de una copia diaria.
    DailyBackup,
    /// Nada se pudo leer: valores por defecto.
    Defaults,
}

/// Documento leído y, si hubo un problema, un aviso para el usuario.
#[derive(Debug)]
pub struct Loaded<T> {
    /// Valor.
    pub value: T,
    /// Origen.
    pub source: LoadSource,
    /// Aviso legible (en español) si el archivo principal no se pudo usar.
    pub notice: Option<String>,
}

/// Acceso a la carpeta de datos.
#[derive(Debug, Clone)]
pub struct Store {
    dir: DataDir,
}

impl Store {
    /// Abre (y crea si hace falta) la carpeta de datos.
    pub fn open(dir: DataDir) -> Result<Self, StoreError> {
        fs::create_dir_all(dir.root.join(BACKUPS_DIR))?;
        Ok(Self { dir })
    }

    /// Carpeta de datos.
    pub fn dir(&self) -> &DataDir {
        &self.dir
    }

    fn path<T: Document>(&self) -> PathBuf {
        self.dir.root.join(T::FILE)
    }

    /// Lee un documento con recuperación automática.
    pub fn load<T: Document>(&self, now_ms: i64) -> Loaded<T> {
        let path = self.path::<T>();
        let error = match read_document::<T>(&path) {
            Ok(Some(value)) => {
                return Loaded {
                    value,
                    source: LoadSource::Primary,
                    notice: None,
                };
            }
            Ok(None) => {
                return Loaded {
                    value: T::default(),
                    source: LoadSource::Fresh,
                    notice: None,
                };
            }
            Err(error) => error,
        };

        // Apartar el archivo dañado (o de una versión más nueva) sin borrarlo.
        let tag = if matches!(error, LoadError::Newer(_)) {
            "newer"
        } else {
            "corrupt"
        };
        let aside = atomic::sibling(&path, &format!(".{tag}-{now_ms}"));
        let kept = fs::rename(&path, &aside).is_ok();
        let kept_note = if kept {
            format!(
                " El archivo original se conserva como {}.",
                aside.file_name().unwrap_or_default().to_string_lossy()
            )
        } else {
            String::new()
        };

        let candidates = std::iter::once((atomic::sibling(&path, ".bak"), LoadSource::Backup))
            .chain(
                self.daily_backups::<T>()
                    .into_iter()
                    .rev()
                    .map(|p| (p, LoadSource::DailyBackup)),
            );
        for (candidate, source) in candidates {
            if let Ok(Some(value)) = read_document::<T>(&candidate) {
                let from = if source == LoadSource::Backup {
                    "la copia de seguridad"
                } else {
                    "la copia diaria más reciente"
                };
                return Loaded {
                    value,
                    source,
                    notice: Some(format!(
                        "{} no se pudo leer ({error}); se ha recuperado de {from}.{kept_note}",
                        T::FILE
                    )),
                };
            }
        }
        Loaded {
            value: T::default(),
            source: LoadSource::Defaults,
            notice: Some(format!(
                "{} no se pudo leer ({error}) y no había copias válidas; se usan los valores por defecto.{kept_note}",
                T::FILE
            )),
        }
    }

    /// Guarda un documento: copia diaria del anterior (si aún no la hay) y escritura
    /// atómica con `*.bak`.
    pub fn save<T: Document>(&self, value: &T, now_ms: i64) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec_pretty(value)?;
        let path = self.path::<T>();
        // Las copias diarias son un extra: si fallan, el guardado sigue.
        let _ = self.rotate_daily::<T>(&path, now_ms);
        atomic::write_atomic(&path, &bytes)?;
        Ok(())
    }

    fn daily_prefix<T: Document>() -> String {
        let stem = T::FILE.trim_end_matches(".json");
        format!("{stem}-")
    }

    /// Copias diarias de un documento, de la más antigua a la más reciente.
    pub fn daily_backups<T: Document>(&self) -> Vec<PathBuf> {
        let prefix = Self::daily_prefix::<T>();
        let mut found: Vec<PathBuf> = fs::read_dir(self.dir.root.join(BACKUPS_DIR))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                    n.starts_with(&prefix)
                        && Path::new(n)
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                })
            })
            .collect();
        found.sort();
        found
    }

    fn rotate_daily<T: Document>(&self, path: &Path, now_ms: i64) -> io::Result<()> {
        if !path.exists() {
            return Ok(());
        }
        let target = self.dir.root.join(BACKUPS_DIR).join(format!(
            "{}{}.json",
            Self::daily_prefix::<T>(),
            utc_date_stamp(now_ms)
        ));
        if !target.exists() {
            fs::copy(path, &target)?;
        }
        let all = self.daily_backups::<T>();
        if all.len() > BACKUPS_KEPT {
            for old in &all[..all.len() - BACKUPS_KEPT] {
                fs::remove_file(old)?;
            }
        }
        Ok(())
    }
}

/// Lee y migra un documento. `Ok(None)` si no existe.
fn read_document<T: Document>(path: &Path) -> Result<Option<T>, LoadError> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if meta.len() > MAX_DOCUMENT_BYTES {
        return Err(LoadError::TooLarge);
    }
    let bytes = fs::read(path)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(LoadError::Json)?;
    migrate::<T>(value).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Theme;
    use crate::discord::backoff::SplitMix64;
    use serde::Deserialize;

    const NOW: i64 = 1_796_469_777_000;
    const DAY: i64 = 86_400_000;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(DataDir::at(dir.path())).unwrap();
        (dir, store)
    }

    #[test]
    fn data_dir_prefers_portable_mode() {
        let exe = tempfile::tempdir().unwrap();
        let appdata = tempfile::tempdir().unwrap();
        let d = DataDir::resolve(exe.path(), Some(appdata.path())).unwrap();
        assert_eq!(d.root, appdata.path().join(APP_FOLDER));
        assert!(!d.portable);
        assert!(matches!(
            DataDir::resolve(exe.path(), None),
            Err(StoreError::NoAppData)
        ));

        fs::write(exe.path().join(PORTABLE_FLAG), b"").unwrap();
        let d = DataDir::resolve(exe.path(), Some(appdata.path())).unwrap();
        assert_eq!(d.root, exe.path().join(PORTABLE_DIR));
        assert!(d.portable);

        fs::remove_file(exe.path().join(PORTABLE_FLAG)).unwrap();
        fs::create_dir(exe.path().join(PORTABLE_DIR)).unwrap();
        let d = DataDir::resolve(exe.path(), None).unwrap();
        assert!(d.portable);
        assert_eq!(d.logs(), exe.path().join("data").join("logs"));
    }

    #[test]
    fn first_run_uses_defaults_silently_and_saves() {
        let (_dir, store) = store();
        let loaded = store.load::<Config>(NOW);
        assert_eq!(loaded.source, LoadSource::Fresh);
        assert!(loaded.notice.is_none());
        let mut config = loaded.value;
        config.theme = Theme::Light;
        store.save(&config, NOW).unwrap();
        let again = store.load::<Config>(NOW);
        assert_eq!(again.source, LoadSource::Primary);
        assert_eq!(again.value, config);
    }

    #[test]
    fn corrupt_file_recovers_from_bak_and_keeps_the_original() {
        let (dir, store) = store();
        let mut c = Config {
            theme: Theme::Light,
            ..Config::default()
        };
        store.save(&c, NOW).unwrap();
        c.theme = Theme::System;
        store.save(&c, NOW).unwrap(); // `.bak` = Light
        fs::write(dir.path().join("config.json"), b"{ roto").unwrap();

        let loaded = store.load::<Config>(NOW + 1);
        assert_eq!(loaded.source, LoadSource::Backup);
        assert_eq!(loaded.value.theme, Theme::Light);
        let notice = loaded.notice.unwrap();
        assert!(notice.contains("config.json") && notice.contains("copia de seguridad"));
        let aside = dir.path().join(format!("config.json.corrupt-{}", NOW + 1));
        assert_eq!(fs::read(aside).unwrap(), b"{ roto");
    }

    #[test]
    fn falls_back_to_the_newest_daily_backup_then_defaults() {
        let (dir, store) = store();
        let mut c = Config::default();
        for (day, theme) in [(0, Theme::Light), (1, Theme::System), (2, Theme::Dark)] {
            c.theme = theme;
            store.save(&c, NOW + day * DAY).unwrap();
        }
        // Copias diarias: día 1 (Light) y día 2 (System).
        assert_eq!(store.daily_backups::<Config>().len(), 2);
        fs::write(dir.path().join("config.json"), b"[]").unwrap();
        fs::write(dir.path().join("config.json.bak"), b"nada").unwrap();
        let loaded = store.load::<Config>(NOW + 3 * DAY);
        assert_eq!(loaded.source, LoadSource::DailyBackup);
        assert_eq!(loaded.value.theme, Theme::System);

        for p in store.daily_backups::<Config>() {
            fs::write(p, b"x").unwrap();
        }
        fs::write(dir.path().join("config.json"), b"x").unwrap();
        let loaded = store.load::<Config>(NOW + 4 * DAY);
        assert_eq!(loaded.source, LoadSource::Defaults);
        assert!(loaded.notice.unwrap().contains("valores por defecto"));
    }

    #[test]
    fn newer_files_are_set_aside_not_overwritten() {
        let (dir, store) = store();
        fs::write(
            dir.path().join("state.json"),
            br#"{"schema":99,"futuro":true}"#,
        )
        .unwrap();
        let loaded = store.load::<State>(NOW);
        assert_eq!(loaded.source, LoadSource::Defaults);
        assert!(loaded.notice.unwrap().contains("versión más nueva"));
        let aside = dir.path().join(format!("state.json.newer-{NOW}"));
        assert!(aside.exists());
    }

    #[test]
    fn daily_backups_rotate_keeping_ten() {
        let (_dir, store) = store();
        let doc = PresetsDoc::with_builtins(&mut SplitMix64::new(1));
        for day in 0..15 {
            store.save(&doc, NOW + day * DAY).unwrap();
        }
        let backups = store.daily_backups::<PresetsDoc>();
        assert_eq!(backups.len(), BACKUPS_KEPT);
        let newest = backups
            .last()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy();
        assert_eq!(
            newest,
            format!("presets-{}.json", utc_date_stamp(NOW + 14 * DAY))
        );
    }

    #[test]
    fn oversized_documents_are_rejected() {
        let (dir, store) = store();
        let big = vec![b' '; usize::try_from(MAX_DOCUMENT_BYTES).unwrap() + 1];
        fs::write(dir.path().join("state.json"), big).unwrap();
        let loaded = store.load::<State>(NOW);
        assert_eq!(loaded.source, LoadSource::Defaults);
        assert!(loaded.notice.unwrap().contains("demasiado grande"));
    }

    // Documento de prueba con dos migraciones (v1 → v2 → v3) para probar el mecanismo.
    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Versioned {
        schema: u32,
        full_name: String,
        retries: u32,
    }

    impl Document for Versioned {
        const FILE: &'static str = "versioned.json";
        const SCHEMA: u32 = 3;
        fn migrations() -> &'static [Migration] {
            &[
                // v1 → v2: `name` pasa a llamarse `full_name`.
                |mut v| {
                    let name = v.get("name").cloned().ok_or("falta name")?;
                    let obj = v.as_object_mut().ok_or("no es un objeto")?;
                    obj.remove("name");
                    obj.insert("full_name".into(), name);
                    Ok(v)
                },
                // v2 → v3: nuevo campo con valor por defecto.
                |mut v| {
                    let obj = v.as_object_mut().ok_or("no es un objeto")?;
                    obj.insert("retries".into(), Value::from(3));
                    Ok(v)
                },
            ]
        }
    }

    #[test]
    fn migrations_run_in_sequence_from_any_version() {
        let v1 = serde_json::json!({"schema": 1, "name": "Ana"});
        let v2 = serde_json::json!({"schema": 2, "full_name": "Ana"});
        let v3 = serde_json::json!({"schema": 3, "full_name": "Ana", "retries": 3});
        let expected = Versioned {
            schema: 3,
            full_name: "Ana".into(),
            retries: 3,
        };
        for fixture in [v1, v2, v3] {
            assert_eq!(migrate::<Versioned>(fixture).unwrap(), expected);
        }
        assert!(matches!(
            migrate::<Versioned>(serde_json::json!({"schema": 1})),
            Err(LoadError::Migration(_))
        ));
        assert!(matches!(
            migrate::<Versioned>(serde_json::json!({"name": "x"})),
            Err(LoadError::MissingSchema)
        ));
        assert!(matches!(
            migrate::<Versioned>(serde_json::json!({"schema": 0})),
            Err(LoadError::MissingSchema)
        ));
        assert!(matches!(
            migrate::<Versioned>(serde_json::json!({"schema": 4})),
            Err(LoadError::Newer(4))
        ));
    }
}
