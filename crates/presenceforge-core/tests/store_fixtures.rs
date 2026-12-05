//! Fixtures de archivos reales en el esquema 1 (`tests/fixtures/v1`).
//!
//! Garantizan que lo que guardó una versión publicada se sigue leyendo igual: si un
//! cambio de formato rompe la lectura de estos archivos, hace falta una migración
//! (`store::Document::migrations`) y fixtures nuevas, nunca editar estas.
//!
//! Para regenerarlas (solo al crear un esquema nuevo):
//! `PF_WRITE_FIXTURES=1 cargo test -p presenceforge-core --test store_fixtures`.

#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use presenceforge_core::builtin;
use presenceforge_core::config::{Config, Mode, Rotation, State, Theme};
use presenceforge_core::discord::backoff::SplitMix64;
use presenceforge_core::library::PresetsDoc;
use presenceforge_core::store::{DataDir, Document, LoadSource, Store};
use serde::Serialize;
use serde_json::Value;

const NOW: i64 = 1_796_469_777_000;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1")
}

fn sample() -> (Config, State, PresetsDoc) {
    let presets = PresetsDoc::with_builtins(&mut SplitMix64::new(42));
    let first = presets.presets[0].id.clone();
    let config = Config {
        theme: Theme::Light,
        app_id: Some("1234567890123456789".into()),
        onboarding_done: true,
        rotation: Rotation {
            enabled: true,
            presets: vec![first.clone(), presets.presets[1].id.clone()],
            ..Rotation::default()
        },
        ..Config::default()
    };
    let state = State {
        mode: Mode::Manual,
        manual_preset: Some(first),
        ..State::default()
    };
    (config, state, presets)
}

/// Lee el archivo sin recuperación ni avisos y comprueba que guardarlo produce el mismo
/// JSON (sin pérdidas ni campos nuevos sorpresa).
fn load_unchanged<T: Document + std::fmt::Debug>(store: &Store) -> T {
    let loaded = store.load::<T>(NOW);
    assert_eq!(loaded.source, LoadSource::Primary, "{}", T::FILE);
    assert!(loaded.notice.is_none(), "{:?}", loaded.notice);
    let original: Value =
        serde_json::from_slice(&fs::read(fixtures().join(T::FILE)).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&loaded.value).unwrap(),
        original,
        "{}",
        T::FILE
    );
    loaded.value
}

fn check<T: Document + PartialEq + std::fmt::Debug>(store: &Store, expected: &T) {
    assert_eq!(&load_unchanged::<T>(store), expected, "{}", T::FILE);
}

fn write<T: Serialize>(name: &str, value: &T) {
    let mut text = serde_json::to_string_pretty(value).unwrap();
    text.push('\n');
    fs::write(fixtures().join(name), text).unwrap();
}

#[test]
fn v1_files_still_load_unchanged() {
    let (config, state, presets) = sample();
    if std::env::var_os("PF_WRITE_FIXTURES").is_some() {
        fs::create_dir_all(fixtures()).unwrap();
        write(Config::FILE, &config);
        write(State::FILE, &state);
        write(PresetsDoc::FILE, &presets);
    }
    let dir = tempfile::tempdir().unwrap();
    for file in [Config::FILE, State::FILE, PresetsDoc::FILE] {
        fs::copy(fixtures().join(file), dir.path().join(file)).unwrap();
    }
    let store = Store::open(DataDir::at(dir.path())).unwrap();
    check(&store, &config);
    check(&store, &state);
    // Los presets incluidos evolucionan (revisiones): la fixture guarda los de la versión
    // 1 y se compara su identidad, no su contenido actual.
    let mut doc = load_unchanged::<PresetsDoc>(&store);
    let ids = |d: &PresetsDoc| d.presets.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&doc), ids(&presets));

    // Al arrancar, los incluidos sin modificar pasan solos a la revisión actual.
    let updated = doc.sync_builtins(&mut SplitMix64::new(1));
    assert_eq!(updated.len(), doc.presets.len());
    for preset in &doc.presets {
        let reference = preset.builtin.as_ref().unwrap();
        let def = builtin::find(&reference.key).unwrap();
        assert_eq!(reference.rev, def.rev, "{}", reference.key);
        assert_eq!(preset.activity, def.activity, "{}", reference.key);
    }
    assert_eq!(ids(&doc), ids(&presets));
}

#[test]
fn v1_files_without_optional_fields_get_defaults() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(Config::FILE), br#"{"schema":1}"#).unwrap();
    fs::write(dir.path().join(State::FILE), br#"{"schema":1}"#).unwrap();
    let store = Store::open(DataDir::at(dir.path())).unwrap();
    let config = store.load::<Config>(NOW);
    assert_eq!(config.source, LoadSource::Primary);
    assert_eq!(config.value, Config::default());
    assert_eq!(store.load::<State>(NOW).value, State::default());
}
