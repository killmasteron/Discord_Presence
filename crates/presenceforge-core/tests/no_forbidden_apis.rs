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
    "crates/presenceforge-core/examples",
    "src-tauri/src",
    "src-tauri/capabilities",
    "src",
];

/// Archivos sueltos que también se inspeccionan.
const SCANNED_FILES: &[&str] = &[
    "src-tauri/tauri.conf.json",
    "src-tauri/build.rs",
    "src-tauri/Cargo.toml",
    "crates/presenceforge-core/Cargo.toml",
    "Cargo.toml",
    "index.html",
];

const SCANNED_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "mts", "cts", "js", "mjs", "cjs", "svelte", "json", "html", "css", "toml",
];

/// `token` está prohibido (§3.3) salvo en estos archivos, con su motivo:
/// - los textos de la UI que **explican** que la app no usa el token;
/// - los «design tokens» del sistema de diseño (variables CSS).
const TOKEN_ALLOWED: &[&str] = &[
    "src/lib/i18n/es.ts",
    "src/lib/i18n/en.ts",
    "src/lib/design/",
];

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
    ("websocket", "conexión de red"),
    ("navigator.sendbeacon", "telemetría"),
    ("eventsource", "conexión de red desde la UI"),
    ("tcpstream", "conexión de red desde Rust"),
    ("tcplistener", "servidor de red"),
    ("udpsocket", "conexión de red desde Rust"),
    // `std::net` en sí no se prohíbe: el validador usa `Ipv6Addr` para analizar URLs.
    ("socketaddr", "dirección de red desde Rust"),
    ("to_socket_addrs", "resolución DNS"),
    ("winhttp", "red desde Rust (WinHTTP)"),
    ("wininet", "red desde Rust (WinINet)"),
    ("urldownloadtofile", "descarga desde Rust"),
    ("win32_networking", "APIs de red de Windows"),
];

/// Se buscan en la línea **sin espacios**: `fetch (` o `globalThis['fetch']` también.
const FORBIDDEN_COMPACT: &[(&str, &str)] = &[
    ("fetch(", "petición de red desde la UI"),
    ("['fetch']", "petición de red desde la UI"),
    ("[\"fetch\"]", "petición de red desde la UI"),
    ("importscripts(", "carga de código remoto"),
];

/// Comandos RPC de Discord distintos de `SET_ACTIVITY` (comparación exacta). La
/// comprobación estructural (`RPC_SHAPED_ALLOWED`) cubre además cualquier otro.
const FORBIDDEN_RPC_COMMANDS: &[&str] = &[
    "AUTHORIZE",
    "AUTHENTICATE",
    "GET_GUILDS",
    "GET_GUILD",
    "GET_CHANNELS",
    "GET_CHANNEL",
    "CREATE_CHANNEL_INVITE",
    "GET_RELATIONSHIPS",
    "GET_USER",
    "GET_IMAGE",
    "SUBSCRIBE",
    "UNSUBSCRIBE",
    "SET_USER_VOICE_SETTINGS",
    "SET_USER_VOICE_SETTINGS_2",
    "SELECT_VOICE_CHANNEL",
    "GET_SELECTED_VOICE_CHANNEL",
    "SELECT_TEXT_CHANNEL",
    "GET_VOICE_SETTINGS",
    "SET_VOICE_SETTINGS",
    "SET_VOICE_SETTINGS_2",
    "SEND_ACTIVITY_JOIN_INVITE",
    "CLOSE_ACTIVITY_REQUEST",
    "CLOSE_ACTIVITY_JOIN_REQUEST",
    "ACTIVITY_INVITE_USER",
    "ACCEPT_ACTIVITY_INVITE",
    "SET_CERTIFIED_DEVICES",
    "CAPTURE_SHORTCUT",
    "START_PURCHASE",
    "GET_SKUS",
    "GET_ENTITLEMENTS",
    "GET_ENTITLEMENT_TICKET",
    "GET_APPLICATION_TICKET",
    "VALIDATE_APPLICATION",
    "SET_OVERLAY_LOCKED",
    "OPEN_OVERLAY_ACTIVITY_INVITE",
    "OPEN_OVERLAY_GUILD_INVITE",
    "OPEN_OVERLAY_VOICE_SETTINGS",
    "SET_USER_ACHIEVEMENT",
    "GET_USER_ACHIEVEMENTS",
    "GET_NETWORKING_CONFIG",
    "NETWORKING_CREATE_TOKEN",
    "SEND_ANALYTICS_EVENT",
    "USER_SETTINGS_GET_LOCALE",
    "GET_PROVIDER_ACCESS_TOKEN",
    "INVITE_BROWSER",
    "DEEP_LINK",
    "BROWSER_HANDOFF",
];

/// Literales con forma de comando RPC (`"PALABRA_PALABRA"`) admitidos en el código Rust
/// del producto: el único comando, un evento que se **recibe** (datos de prueba del
/// protocolo) y variables de entorno.
const RPC_SHAPED_ALLOWED: &[&str] = &[
    "SET_ACTIVITY",
    "ACTIVITY_JOIN",
    "PRESENCEFORGE_LOG",
    "CARGO_PKG_VERSION",
    "CARGO_MANIFEST_DIR",
];

/// Crates de red que no deben entrar en el árbol de dependencias.
const FORBIDDEN_CRATES: &[&str] = &[
    "reqwest",
    "rustls",
    "native-tls",
    "h2",
    "tauri-plugin-http",
    "tauri-plugin-updater",
    "tauri-plugin-websocket",
    "tauri-plugin-upload",
    "tauri-plugin-opener",
    "tauri-plugin-shell",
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
    "@tauri-apps/plugin-opener",
    "@tauri-apps/plugin-updater",
    "@tauri-apps/plugin-websocket",
    "@tauri-apps/plugin-upload",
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

/// Literales `"ABC_DEF…"` de una línea.
fn rpc_shaped_literals(line: &str) -> Vec<&str> {
    line.split('"')
        .skip(1)
        .step_by(2)
        .filter(|lit| {
            lit.contains('_')
                && !lit.starts_with('_')
                && !lit.ends_with('_')
                && lit
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        })
        .collect()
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

    let root = repo_root();
    let mut violations = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("archivo de código legible");
        let relative = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        let token_allowed = TOKEN_ALLOWED.iter().any(|p| relative.starts_with(p));
        let is_rust = file.extension().is_some_and(|e| e == "rs");
        for (n, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            for (needle, why) in FORBIDDEN_INSENSITIVE {
                if lower.contains(needle) {
                    violations.push(format!("{}:{} · «{needle}» ({why})", file.display(), n + 1));
                }
            }
            let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
            for (needle, why) in FORBIDDEN_COMPACT {
                if compact.contains(needle) {
                    violations.push(format!("{}:{} · «{needle}» ({why})", file.display(), n + 1));
                }
            }
            if !token_allowed && lower.contains("token") {
                violations.push(format!(
                    "{}:{} · «token» (la app nunca usa tokens de Discord)",
                    file.display(),
                    n + 1
                ));
            }
            if is_rust {
                for lit in rpc_shaped_literals(line) {
                    if !RPC_SHAPED_ALLOWED.contains(&lit) {
                        violations.push(format!(
                            "{}:{} · literal «{lit}» con forma de comando RPC (solo SET_ACTIVITY)",
                            file.display(),
                            n + 1
                        ));
                    }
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
fn rpc_shaped_literals_are_found() {
    assert_eq!(
        rpc_shaped_literals(r#"{"cmd":"GET_USER","x":"a_b","y":"SET_ACTIVITY"}"#),
        ["GET_USER", "SET_ACTIVITY"]
    );
    assert_eq!(rpc_shaped_literals(r#""READY" "_X""#), Vec::<String>::new());
}

#[test]
fn word_matching_respects_boundaries() {
    assert!(contains_word("cmd: \"AUTHORIZE\"", "AUTHORIZE"));
    assert!(!contains_word("PRE_AUTHORIZE_X", "AUTHORIZE"));
    assert!(!contains_word("GET_GUILDS", "GET_GUILD"));
}
