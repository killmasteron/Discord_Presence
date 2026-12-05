//! Escritura atómica: `*.tmp` → `sync_all` → copia del actual a `*.bak` → `rename`.
//!
//! En cualquier punto en que se corte (apagón, proceso matado), en disco queda el archivo
//! anterior completo o el nuevo completo, nunca uno a medias. `rename` sobre un archivo
//! existente en Windows usa `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Paso completado de la escritura (para inyectar fallos en las pruebas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// El temporal tiene los bytes nuevos.
    TmpWritten,
    /// El temporal está en disco (`sync_all`).
    Synced,
    /// El archivo anterior está copiado en `*.bak`.
    BackedUp,
    /// El temporal sustituyó al archivo.
    Replaced,
}

/// Ruta hermana con un sufijo (`config.json` → `config.json.tmp`).
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Escribe `bytes` en `path` de forma atómica.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(path, bytes, |_| Ok(()))
}

/// Escribe `bytes` en un archivo elegido por el usuario (exportar): igual de atómico,
/// pero sin dejar `*.bak` junto a él, porque ya confirmó que se sobrescribe.
pub fn write_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = sibling(path, ".tmp");
    let result = (|| {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() && tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Como [`write_atomic`], llamando a `hook` tras cada paso; si `hook` falla, la
/// escritura se aborta en ese punto (simula un corte).
pub fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    mut hook: impl FnMut(Step) -> io::Result<()>,
) -> io::Result<()> {
    let tmp = sibling(path, ".tmp");
    let result = (|| {
        {
            let mut file = File::create(&tmp)?;
            file.write_all(bytes)?;
            hook(Step::TmpWritten)?;
            file.sync_all()?;
        }
        hook(Step::Synced)?;
        if path.exists() {
            fs::copy(path, sibling(path, ".bak"))?;
        }
        hook(Step::BackedUp)?;
        fs::rename(&tmp, path)?;
        hook(Step::Replaced)
    })();
    if result.is_err() && tmp.exists() {
        // Limpieza en el mejor esfuerzo: el archivo bueno sigue intacto.
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_leaves_no_backup_or_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pfpreset");
        write_replacing(&path, b"uno").unwrap();
        write_replacing(&path, b"dos").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"dos");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn replaces_and_keeps_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        write_atomic(&path, b"uno").unwrap();
        assert!(!sibling(&path, ".bak").exists());
        write_atomic(&path, b"dos").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"dos");
        assert_eq!(fs::read(sibling(&path, ".bak")).unwrap(), b"uno");
        assert!(!sibling(&path, ".tmp").exists());
    }

    #[test]
    fn a_cut_at_any_step_never_loses_the_original() {
        for fail_at in [
            Step::TmpWritten,
            Step::Synced,
            Step::BackedUp,
            Step::Replaced,
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("a.json");
            write_atomic(&path, b"original").unwrap();
            let result = write_atomic_with(&path, b"nuevo", |step| {
                if step == fail_at {
                    Err(io::Error::other("corte simulado"))
                } else {
                    Ok(())
                }
            });
            assert!(result.is_err());
            let now = fs::read(&path).unwrap();
            if fail_at == Step::Replaced {
                assert_eq!(now, b"nuevo");
            } else {
                assert_eq!(now, b"original", "fallo en {fail_at:?}");
            }
            assert!(!sibling(&path, ".tmp").exists());
        }
    }

    #[test]
    fn missing_folder_is_an_error_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("no").join("existe.json");
        assert!(write_atomic(&path, b"x").is_err());
        assert_eq!(
            sibling(Path::new("c.json"), ".bak"),
            PathBuf::from("c.json.bak")
        );
    }
}
