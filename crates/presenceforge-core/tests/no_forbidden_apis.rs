//! Guardia de seguridad (§3.2 de la especificación, `docs/SECURITY.md`).
//!
//! Recorre el código fuente del producto (núcleo, shell y frontend) y falla si aparece
//! cualquier indicio de algo prohibido: API REST o Gateway de Discord, lectura de los
//! datos del cliente de Discord, manipulación de procesos ajenos, comandos RPC distintos
//! de `SET_ACTIVITY` o clientes de red. También revisa `Cargo.lock` y `package.json` en
//! busca de dependencias de red.
//!
//! Es una red de seguridad textual: no sustituye a la revisión, pero hace imposible que
//! algo así entre sin que el test lo señale.
#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)] // Código de test.

use std::fs;
use std::path::{Path, PathBuf};

/// Raíz del repositorio (dos niveles por encima de este crate).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Carpetas de código del producto que se inspeccionan.
const SCANNED_DIRS: &[&str] = &[
    "crates/presenceforge-core/src",
    "src-tauri/src",
    "src-tauri/capabilities",
    "src",
];

/// Archivos sueltos que también se inspeccionan.
const SCANNED_FILES: &[&str] = &[
    "src-tauri/tauri.conf.json",
    "src-tauri/build.rs",
    "index.html",
];

const SCANNED_EXTENSIONS: &[&str] = &["rs", "ts", "js", "mjs", "svelte", "json", "html", "css"];

/// Fragmentos prohibidos (comparación sin distinguir mayúsculas) y el motivo.
const FORBIDDEN_INSENSITIVE: &[(&str, &str)] = &[
    ("discord.com/api", "API REST de Discord"),
    ("discordapp.com/api", "API REST de Discord"),
    ("gateway.discord.gg", "Gateway de Discord"),
    ("discord.gg/api", "API de Discord"),
    ("leveldb", "almacenamiento interno del cliente de Discord"),
    (
        "local storage",
        "almacenamiento interno del cliente de Discord",
    ),
    (
        "localstorage",
        "almacenamiento local (los datos viven en el store de Rust)",
    ),
    (
        "roaming\\\\discord",
        "carpeta de datos del cliente de Discord",
    ),
    ("roaming/discord", "carpeta de datos del cliente de Discord"),
    (
        "discordcanary\\\\",
        "carpeta de datos del cliente de Discord",
    ),
    ("discordptb\\\\", "carpeta de datos del cliente de Discord"),
    ("authorization:", "cabecera de autenticación"),
    ("bearer ", "token de autenticación"),
    ("readprocessmemory", "lectura de memoria de otro proceso"),
    ("writeprocessmemory", "escritura en memoria de otro proceso"),
    ("createremotethread", "inyección de código"),
    ("virtualallocex", "inyección de código"),
    ("setwindowshookex", "inyección o captura global"),
    ("openprocess", "acceso a otros procesos"),
    ("xmlhttprequest", "petición de red desde la UI"),
    ("new websocket", "conexión de red desde la UI"),
    ("fetch(", "petición de red desde la UI"),
    ("navigator.sendbeacon", "telemetría"),
];

/// Comandos RPC de Discord distintos de `SET_ACTIVITY` (comparación exacta).
const FORBIDDEN_RPC_COMMANDS: &[&str] = &[
    "AUTHORIZE",
    "AUTHENTICATE",
    "GET_GUILDS",
    "GET_GUILD",
    "GET_CHANNELS",
    "GET_CHANNEL",
    "SUBSCRIBE",
    "UNSUBSCRIBE",
    "SET_USER_VOICE_SETTINGS",
    "SELECT_VOICE_CHANNEL",
    "GET_SELECTED_VOICE_CHANNEL",
    "SELECT_TEXT_CHANNEL",
    "GET_VOICE_SETTINGS",
    "SET_VOICE_SETTINGS",
    "SEND_ACTIVITY_JOIN_INVITE",
    "CLOSE_ACTIVITY_REQUEST",
    "SET_CERTIFIED_DEVICES",
    "CAPTURE_SHORTCUT",
];

/// Crates de red que no deben entrar en el árbol de dependencias.
const FORBIDDEN_CRATES: &[&str] = &[
    "reqwest",
    "ureq",
    "isahc",
    "attohttpc",
    "minreq",
    "surf",
    "curl",
    "tungstenite",
    "tokio-tungstenite",
    "async-tungstenite",
    "hyper",
    "hyper-util",
    "discord-sdk",
    "discord_game_sdk",
];

/// Paquetes npm de red o telemetría que no deben aparecer en `package.json`.
const FORBIDDEN_NPM: &[&str] = &[
    "axios",
    "node-fetch",
    "ky",
    "got",
    "ws",
    "socket.io-client",
    "@sentry/",
    "posthog",
    "mixpanel",
    "@vercel/analytics",
    "@tauri-apps/plugin-http",
    "@tauri-apps/plugin-shell",
    "@tauri-apps/plugin-fs",
];

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| SCANNED_EXTENSIONS.contains(&e))
        {
            out.push(path);
        }
    }
}

fn scanned_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut files = Vec::new();
    for dir in SCANNED_DIRS {
        collect_files(&root.join(dir), &mut files);
    }
    for file in SCANNED_FILES {
        let path = root.join(file);
        if path.is_file() {
            files.push(path);
        }
    }
    files
}

fn is_word_boundary(c: Option<char>) -> bool {
    c.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
}

fn contains_word(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(i, _)| {
        is_word_boundary(line[..i].chars().next_back())
            && is_word_boundary(line[i + word.len()..].chars().next())
    })
}

#[test]
fn source_tree_has_no_forbidden_apis() {
    let files = scanned_files();
    assert!(
        files
            .iter()
            .any(|f| f.extension().is_some_and(|e| e == "rs")),
        "no se encontró código Rust que inspeccionar: ¿cambió la estructura del repositorio?"
    );

    let mut violations = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("archivo de código legible");
        for (n, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            for (needle, why) in FORBIDDEN_INSENSITIVE {
                if lower.contains(needle) {
                    violations.push(format!("{}:{} · «{needle}» ({why})", file.display(), n + 1));
                }
            }
            for cmd in FORBIDDEN_RPC_COMMANDS {
                if contains_word(line, cmd) {
                    violations.push(format!(
                        "{}:{} · comando RPC «{cmd}» (solo se permite SET_ACTIVITY)",
                        file.display(),
                        n + 1
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "APIs prohibidas:\n{}",
        violations.join("\n")
    );
}

/// Plataformas para las que se distribuye la app. `Cargo.lock` lista también las
/// dependencias de otras plataformas (p. ej. Tauri usa `reqwest` solo en Android/iOS),
/// así que se inspecciona el árbol que realmente se compila para cada objetivo.
const SHIPPED_TARGETS: &[&str] = &["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"];

#[test]
fn dependency_tree_has_no_network_crates() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    for target in SHIPPED_TARGETS {
        let output = std::process::Command::new(&cargo)
            .current_dir(repo_root())
            .args([
                "tree",
                "--workspace",
                "--locked",
                "--offline",
                "--target",
                target,
            ])
            .args([
                "--edges",
                "normal,build",
                "--prefix",
                "none",
                "--format",
                "{p}",
            ])
            .output()
            .expect("cargo tree ejecutable");
        assert!(
            output.status.success(),
            "cargo tree falló para {target}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8_lossy(&output.stdout);
        assert!(
            tree.lines().any(|line| line.starts_with("tauri ")),
            "el árbol de {target} no contiene tauri: ¿cambió el formato de cargo tree?"
        );
        let mut found: Vec<&str> = tree
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .filter(|name| FORBIDDEN_CRATES.contains(name))
            .collect();
        found.sort_unstable();
        found.dedup();
        assert!(
            found.is_empty(),
            "crates de red compiladas para {target}: {found:?}"
        );
    }
}

#[test]
fn npm_manifest_has_no_network_or_telemetry_packages() {
    let path = repo_root().join("package.json");
    let manifest = fs::read_to_string(&path).expect("package.json presente");
    let found: Vec<&str> = FORBIDDEN_NPM
        .iter()
        .copied()
        .filter(|pkg| {
            if pkg.ends_with('/') {
                manifest.contains(&format!("\"{pkg}"))
            } else {
                manifest.contains(&format!("\"{pkg}\":"))
            }
        })
        .collect();
    assert!(
        found.is_empty(),
        "paquetes prohibidos en package.json: {found:?}"
    );
}

#[test]
fn word_matching_respects_boundaries() {
    assert!(contains_word("cmd: \"AUTHORIZE\"", "AUTHORIZE"));
    assert!(!contains_word("PRE_AUTHORIZE_X", "AUTHORIZE"));
    assert!(!contains_word("GET_GUILDS", "GET_GUILD"));
}
