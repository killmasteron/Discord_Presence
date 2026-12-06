//! Llamadas a Windows: zona horaria, idioma, lista de procesos (solo nombres), versión,
//! inicio con Windows (HKCU), abrir URLs y el diálogo de WebView2 ausente.
//!
//! Es el único módulo con `unsafe` (D-043): cada bloque llama a una API documentada con
//! búferes propios y del tamaño correcto. Nunca se abren procesos ajenos ni se lee su
//! memoria: Toolhelp32 solo devuelve nombres de ejecutable.
#![allow(unsafe_code)]

use std::collections::HashSet;
use std::io;

use presenceforge_core::engine::ProcessLister;
use presenceforge_core::engine::automation::exe_key;
use presenceforge_core::template::Lang;
use presenceforge_core::time::LocalOffset;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY, REG_SZ, REG_VALUE_TYPE,
    RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONWARNING, MB_YESNO, MessageBoxW, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR, w};

/// Milisegundos entre 1601-01-01 (FILETIME) y 1970-01-01.
const FILETIME_UNIX_OFFSET_MS: i64 = 11_644_473_600_000;

fn to_filetime(utc_ms: i64) -> FILETIME {
    let ticks = u64::try_from((utc_ms + FILETIME_UNIX_OFFSET_MS).max(0)).unwrap_or(0) * 10_000;
    FILETIME {
        dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

fn from_filetime(ft: FILETIME) -> i64 {
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    i64::try_from(ticks / 10_000).unwrap_or(0) - FILETIME_UNIX_OFFSET_MS
}

/// Desfase local con las reglas de horario de verano de Windows.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WindowsOffset;

impl LocalOffset for WindowsOffset {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        let utc_ft = to_filetime(utc_ms);
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        let mut local_ft = FILETIME::default();
        // SAFETY: punteros a variables locales válidas durante las llamadas.
        let ok = unsafe {
            FileTimeToSystemTime(&raw const utc_ft, &raw mut utc).is_ok()
                && SystemTimeToTzSpecificLocalTimeEx(None, &raw const utc, &raw mut local).is_ok()
                && SystemTimeToFileTime(&raw const local, &raw mut local_ft).is_ok()
        };
        if !ok {
            return 0;
        }
        let diff = from_filetime(local_ft) - utc_ms;
        // Redondeo al minuto más cercano (los desfases reales son minutos enteros).
        i32::try_from((diff + 30_000).div_euclid(60_000)).unwrap_or(0)
    }
}

/// Idioma de la interfaz de Windows: español si el idioma principal es español.
pub(crate) fn system_lang() -> Lang {
    // SAFETY: sin argumentos.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    // LANG_SPANISH = 0x0A en los 10 bits bajos.
    if lang_id & 0x3FF == 0x0A {
        Lang::Es
    } else {
        Lang::En
    }
}

/// Procesos con Toolhelp32 (solo nombres).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Toolhelp;

impl ProcessLister for Toolhelp {
    fn running(&self) -> io::Result<HashSet<String>> {
        // SAFETY: instantánea de procesos; el handle se cierra con `OwnedHandle`.
        let snapshot =
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.map_err(io::Error::other)?;
        // SAFETY: el handle es nuestro y válido; `Owned` lo cierra al salir.
        let snapshot = unsafe { windows::core::Owned::new(snapshot) };
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0),
            ..Default::default()
        };
        let mut names = HashSet::new();
        // SAFETY: `entry` vive durante el recorrido y lleva `dwSize` correcto.
        let mut next = unsafe { Process32FirstW(*snapshot, &raw mut entry) };
        while next.is_ok() {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            names.insert(exe_key(&String::from_utf16_lossy(&entry.szExeFile[..len])));
            // SAFETY: igual que arriba.
            next = unsafe { Process32NextW(*snapshot, &raw mut entry) };
        }
        Ok(names)
    }
}

fn read_string(root: HKEY, key: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
    // SAFETY: búfer local con su tamaño en bytes.
    let status = unsafe {
        RegGetValueW(
            root,
            key,
            value,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// Número de compilación de Windows (22000+ = Windows 11).
pub(crate) fn windows_build() -> u32 {
    read_string(
        HKEY_LOCAL_MACHINE,
        w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
        w!("CurrentBuildNumber"),
    )
    .and_then(|b| b.trim().parse().ok())
    .unwrap_or(0)
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_VALUE: PCWSTR = w!("PresenceForge");

/// Orden registrada para el inicio con Windows.
pub(crate) fn autostart_command(exe: &std::path::Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

/// Valor actual del inicio con Windows (`None` si no está).
pub(crate) fn autostart_read() -> Option<String> {
    read_string(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE)
}

/// ¿Lo desactivó el usuario desde el Administrador de tareas? (solo se lee).
pub(crate) fn autostart_disabled_by_user() -> bool {
    let mut data = [0u8; 12];
    let mut size = u32::try_from(data.len()).unwrap_or(0);
    let mut kind = REG_VALUE_TYPE::default();
    // SAFETY: búfer local con su tamaño.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            RUN_VALUE,
            RRF_RT_REG_BINARY,
            Some(&raw mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    // Primer byte impar (0x03) = desactivado; par (0x02/0x06) o ausente = activado.
    status == ERROR_SUCCESS && kind == REG_BINARY && size > 0 && data[0] & 1 == 1
}

/// Activa o desactiva el inicio con Windows (solo HKCU).
pub(crate) fn autostart_write(command: Option<&str>) -> io::Result<()> {
    let status = match command {
        Some(command) => {
            let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = u32::try_from(wide.len() * 2).map_err(io::Error::other)?;
            // SAFETY: `wide` termina en 0 y `bytes` es su tamaño exacto.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN_KEY,
                    RUN_VALUE,
                    REG_SZ.0,
                    Some(wide.as_ptr().cast()),
                    bytes,
                )
            }
        }
        // SAFETY: claves constantes.
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) } {
            e if e == ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
            e => e,
        },
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(
            i32::try_from(status.0).unwrap_or(-1),
        ))
    }
}

/// Abre una URL ya validada en el navegador predeterminado.
pub(crate) fn open_url(url: &str) -> io::Result<()> {
    let url = HSTRING::from(url);
    // SAFETY: cadenas válidas durante la llamada; sin ventana padre.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &url,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute devuelve un valor > 32 si tuvo éxito.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::other("no se pudo abrir el navegador"))
    }
}

/// Página oficial del instalador de WebView2.
pub(crate) const WEBVIEW2_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// Diálogo nativo cuando falta WebView2 (nunca fallar en silencio).
pub(crate) fn webview2_missing_dialog(lang: Lang) {
    let (text, title) = match lang {
        Lang::Es => (
            "PresenceForge necesita Microsoft Edge WebView2 Runtime, que no está instalado.\n\n¿Abrir la página oficial de Microsoft para descargarlo?",
            "Falta WebView2",
        ),
        Lang::En => (
            "PresenceForge needs the Microsoft Edge WebView2 Runtime, which is not installed.\n\nOpen Microsoft's official download page?",
            "WebView2 is missing",
        ),
    };
    // SAFETY: cadenas válidas durante la llamada.
    let answer = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_YESNO | MB_ICONWARNING,
        )
    };
    if answer == IDYES {
        let _ = open_url(WEBVIEW2_URL);
    }
}

/// Pide a WebView2 que gaste poca memoria (`low`) o la normal. Con la ventana minimizada
/// suelta cachés y recorta sus procesos; al restaurarla vuelve a lo normal. No suspende la
/// página: los eventos y los temporizadores de la UI siguen funcionando.
pub(crate) fn webview_memory_low<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows::core::Interface;

    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let result = window.with_webview(move |webview| {
        // SAFETY: llamadas COM sobre el controlador vivo que entrega Tauri, en el hilo de
        // la UI. Una WebView2 antigua sin `ICoreWebView2_19` hace fallar `cast` (se ignora).
        let applied = unsafe { webview.controller().CoreWebView2() }
            .and_then(|core| core.cast::<ICoreWebView2_19>())
            .and_then(|core| unsafe { core.SetMemoryUsageTargetLevel(level) });
        if let Err(error) = applied {
            tracing::debug!(%error, "WebView2 no admite el nivel de memoria");
        }
    });
    if let Err(error) = result {
        tracing::debug!(%error, "no se pudo cambiar el nivel de memoria de WebView2");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_round_trip() {
        for ms in [0, 1_796_481_432_000, 86_400_000 * 365] {
            assert_eq!(from_filetime(to_filetime(ms)), ms);
        }
    }

    #[test]
    fn offset_is_sane() {
        let offset = WindowsOffset.offset_minutes(1_796_481_432_000);
        assert!((-14 * 60..=14 * 60).contains(&offset));
    }

    #[test]
    fn toolhelp_sees_this_process() {
        let names = Toolhelp.running().unwrap();
        let me = std::env::current_exe().unwrap();
        let me = exe_key(&me.file_name().unwrap().to_string_lossy());
        assert!(
            names.contains(&me),
            "{me} no está en {} procesos",
            names.len()
        );
    }

    #[test]
    fn windows_build_is_known() {
        assert!(windows_build() > 10_000);
        assert_eq!(
            autostart_command(std::path::Path::new("C:\\a b\\p.exe")),
            "\"C:\\a b\\p.exe\" --tray"
        );
    }
}
