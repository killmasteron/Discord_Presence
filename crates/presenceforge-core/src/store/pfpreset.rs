//! Importar y exportar presets (`.pfpreset`).
//!
//! Formato: `{ "format": "presenceforge.presets", "schema": 1, "exportedAt": <ms>,
//! "presets": [ { title, tags, appId?, activity } ] }`. Al importar se valida todo
//! (tamaño ≤ 1 MiB, ≤ 500 presets, esquema estricto, límites de cada campo) y se generan
//! ids nuevos; nunca se importa la marca de «predeterminado» ni se ejecuta nada.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::discord::backoff::SplitMix64;
use crate::library::PresetsDoc;
use crate::preset::{ActivityTemplate, Preset, PresetId};

/// Valor del campo `format`.
pub const FORMAT: &str = "presenceforge.presets";
/// Versión del formato.
pub const SCHEMA: u32 = 1;
/// Tamaño máximo del archivo.
pub const MAX_BYTES: usize = 1024 * 1024;
/// Presets por archivo.
pub const MAX_PRESETS: usize = 500;
/// Extensión de los archivos.
pub const EXTENSION: &str = "pfpreset";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PresetFile {
    format: String,
    schema: u32,
    exported_at: u64,
    presets: Vec<ExportedPreset>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ExportedPreset {
    title: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    app_id: Option<String>,
    activity: ActivityTemplate,
}

/// Archivo `.pfpreset` rechazado, con un mensaje para personas.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ImportError {
    /// Demasiado grande.
    #[error("el archivo pesa más de {max_kib} KiB")]
    TooLarge {
        /// Máximo en KiB.
        max_kib: usize,
    },
    /// No es JSON.
    #[error("el archivo no es un .pfpreset válido (no es JSON)")]
    NotJson,
    /// Otro formato.
    #[error("el archivo no es un .pfpreset de PresenceForge")]
    WrongFormat,
    /// Versión más nueva.
    #[error("el archivo viene de una versión más nueva de PresenceForge (formato {found})")]
    NewerSchema {
        /// Versión encontrada.
        found: u64,
    },
    /// Estructura incorrecta.
    #[error("el archivo tiene una estructura incorrecta: {0}")]
    Structure(String),
    /// Sin presets.
    #[error("el archivo no contiene presets")]
    Empty,
    /// Demasiados presets.
    #[error("el archivo contiene más de {max} presets")]
    TooMany {
        /// Máximo.
        max: usize,
    },
    /// Un preset no es válido.
    #[error("el preset {index} («{title}») no es válido: {reason}")]
    Invalid {
        /// Posición (desde 1).
        index: usize,
        /// Título tal como viene.
        title: String,
        /// Motivo.
        reason: String,
    },
    /// No cabe en la biblioteca.
    #[error("no caben en la biblioteca (máximo {max} presets)")]
    LibraryFull {
        /// Máximo.
        max: usize,
    },
}

/// Exporta presets (con o sin su Application ID, que es público).
pub fn export(presets: &[&Preset], include_app_id: bool, now_ms: u64) -> String {
    let file = PresetFile {
        format: FORMAT.to_owned(),
        schema: SCHEMA,
        exported_at: now_ms,
        presets: presets
            .iter()
            .map(|p| ExportedPreset {
                title: p.title.clone(),
                tags: p.tags.clone(),
                app_id: if include_app_id {
                    p.app_id.clone().filter(|id| !id.trim().is_empty())
                } else {
                    None
                },
                activity: p.activity.clone(),
            })
            .collect(),
    };
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// Lee y valida un `.pfpreset`; devuelve presets del usuario con ids nuevos.
pub fn parse(bytes: &[u8], rng: &mut SplitMix64) -> Result<Vec<Preset>, ImportError> {
    if bytes.len() > MAX_BYTES {
        return Err(ImportError::TooLarge {
            max_kib: MAX_BYTES / 1024,
        });
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| ImportError::NotJson)?;
    if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(ImportError::WrongFormat);
    }
    match value.get("schema").and_then(Value::as_u64) {
        Some(n) if n > u64::from(SCHEMA) => return Err(ImportError::NewerSchema { found: n }),
        Some(n) if n == u64::from(SCHEMA) => {}
        _ => return Err(ImportError::WrongFormat),
    }
    if let Some(count) = value.get("presets").and_then(Value::as_array).map(Vec::len) {
        if count == 0 {
            return Err(ImportError::Empty);
        }
        if count > MAX_PRESETS {
            return Err(ImportError::TooMany { max: MAX_PRESETS });
        }
    }
    let file: PresetFile =
        serde_json::from_value(value).map_err(|e| ImportError::Structure(e.to_string()))?;
    file.presets
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let preset = Preset {
                id: PresetId::generate(rng),
                title: p.title.trim().to_owned(),
                tags: p.tags,
                favorite: false,
                app_id: p.app_id,
                builtin: None,
                activity: p.activity,
            };
            preset
                .check()
                .map(|()| preset.clone())
                .map_err(|e| ImportError::Invalid {
                    index: i + 1,
                    title: preset.title.chars().take(40).collect(),
                    reason: e.to_string(),
                })
        })
        .collect()
}

/// Importa al final de la biblioteca (todo o nada) y devuelve los ids nuevos.
pub fn import_into(
    doc: &mut PresetsDoc,
    bytes: &[u8],
    rng: &mut SplitMix64,
) -> Result<Vec<PresetId>, ImportError> {
    let presets = parse(bytes, rng)?;
    if doc.presets.len() + presets.len() > PresetsDoc::MAX_PRESETS {
        return Err(ImportError::LibraryFull {
            max: PresetsDoc::MAX_PRESETS,
        });
    }
    let mut ids = Vec::with_capacity(presets.len());
    for mut preset in presets {
        // Ids nuevos que no choquen con los de la biblioteca ni entre sí.
        if doc.get(&preset.id).is_some() {
            preset.id = doc.fresh_id(rng);
        }
        ids.push(preset.id.clone());
        doc.presets.push(preset);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::Field;
    use serde_json::json;

    fn rng() -> SplitMix64 {
        SplitMix64::new(5)
    }

    fn library() -> PresetsDoc {
        PresetsDoc::with_builtins(&mut rng())
    }

    #[test]
    fn roundtrip_keeps_content_and_regenerates_ids() {
        let mut doc = library();
        doc.presets[0].app_id = Some("1234567890123456789".into());
        doc.presets[0].favorite = true;
        doc.presets[1].activity.details = Field::on("Con {time} y emoji 🎮".into());
        let refs: Vec<&Preset> = doc.presets.iter().collect();
        let text = export(&refs, true, 1_796_469_777_000);

        let imported = parse(text.as_bytes(), &mut SplitMix64::new(77)).unwrap();
        assert_eq!(imported.len(), doc.presets.len());
        for (a, b) in doc.presets.iter().zip(&imported) {
            assert_eq!(a.title, b.title);
            assert_eq!(a.tags, b.tags);
            assert_eq!(a.activity, b.activity);
            assert_eq!(a.app_id, b.app_id);
            assert_ne!(a.id, b.id);
            assert!(b.builtin.is_none() && !b.favorite);
        }
        // Exportar lo importado produce el mismo archivo (salvo la fecha).
        let again: Vec<&Preset> = imported.iter().collect();
        assert_eq!(export(&again, true, 1_796_469_777_000), text);
    }

    #[test]
    fn app_id_can_be_left_out() {
        let mut doc = library();
        doc.presets[0].app_id = Some("1234567890123456789".into());
        let text = export(&[&doc.presets[0]], false, 0);
        assert!(!text.contains("appId"));
    }

    #[test]
    fn invalid_files_get_human_errors() {
        let mut r = rng();
        let good: Value =
            serde_json::from_str(&export(&[&library().presets[0]], false, 0)).unwrap();
        let with = |f: &dyn Fn(&mut Value)| {
            let mut v = good.clone();
            f(&mut v);
            serde_json::to_vec(&v).unwrap()
        };
        let cases: Vec<(Vec<u8>, ImportError)> = vec![
            (
                vec![b' '; MAX_BYTES + 1],
                ImportError::TooLarge { max_kib: 1024 },
            ),
            (b"no es json".to_vec(), ImportError::NotJson),
            (
                with(&|v| v["format"] = json!("otro")),
                ImportError::WrongFormat,
            ),
            (
                with(&|v| v["schema"] = json!(2)),
                ImportError::NewerSchema { found: 2 },
            ),
            (
                with(&|v| v["schema"] = json!("1")),
                ImportError::WrongFormat,
            ),
            (with(&|v| v["presets"] = json!([])), ImportError::Empty),
            (
                with(&|v| {
                    let one = v["presets"][0].clone();
                    v["presets"] = Value::Array(vec![one; MAX_PRESETS + 1]);
                }),
                ImportError::TooMany { max: MAX_PRESETS },
            ),
        ];
        for (bytes, expected) in cases {
            assert_eq!(parse(&bytes, &mut r).unwrap_err(), expected);
        }
        let err = parse(&with(&|v| v["presets"][0]["hack"] = json!(1)), &mut r).unwrap_err();
        assert!(matches!(err, ImportError::Structure(_)), "{err}");
        let err = parse(&with(&|v| v["presets"][0]["title"] = json!("")), &mut r).unwrap_err();
        assert!(
            matches!(err, ImportError::Invalid { index: 1, .. }),
            "{err}"
        );
        assert!(err.to_string().contains("preset 1"));
        let err = parse(&with(&|v| v["presets"][0]["appId"] = json!("12")), &mut r).unwrap_err();
        assert!(matches!(err, ImportError::Invalid { .. }));
    }

    #[test]
    fn import_appends_all_or_nothing() {
        let mut doc = library();
        let before = doc.presets.len();
        let text = export(&[&doc.presets[0], &doc.presets[1]], false, 0);
        let ids = import_into(&mut doc, text.as_bytes(), &mut rng()).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(doc.presets.len(), before + 2);
        assert_eq!(doc.presets[before].id, ids[0]);
        // Importar otra vez con el mismo generador no repite ids.
        let again = import_into(&mut doc, text.as_bytes(), &mut rng()).unwrap();
        let mut all: Vec<_> = doc.presets.iter().map(|p| p.id.clone()).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), doc.presets.len());
        assert_eq!(again.len(), 2);

        let mut full = PresetsDoc::default();
        let template = doc.presets[0].clone();
        full.presets = vec![template; PresetsDoc::MAX_PRESETS - 1];
        assert_eq!(
            import_into(&mut full, text.as_bytes(), &mut rng()),
            Err(ImportError::LibraryFull {
                max: PresetsDoc::MAX_PRESETS
            })
        );
        assert_eq!(full.presets.len(), PresetsDoc::MAX_PRESETS - 1);
    }
}
