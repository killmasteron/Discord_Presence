//! Eventos del motor hacia la UI y la bandeja.
//!
//! Instantáneas y estado solo se emiten con la UI lista: al recrear la ventana, la UI
//! pide `get_snapshot` y no depende de eventos perdidos. Los **avisos** no se pueden
//! reconstruir así: mientras la UI no está lista (arranque, ventana en la bandeja o
//! cargando) se guardan en [`PendingToasts`] y se entregan en `ui_ready`.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use presenceforge_core::engine::view::Toast;
use presenceforge_core::engine::{EngineEvent, EventSink};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

use crate::{tray, window};

/// Nombres de los eventos.
pub(crate) const SNAPSHOT: &str = "snapshot";
pub(crate) const STATUS: &str = "status";
pub(crate) const TOAST: &str = "toast";

/// Como mucho tantos avisos pendientes (los más recientes).
const PENDING_MAX: usize = 8;

/// Avisos a la espera de una UI que los escuche.
#[derive(Debug, Default)]
pub(crate) struct PendingToasts {
    inner: Mutex<Pending>,
}

#[derive(Debug, Default)]
struct Pending {
    ready: bool,
    toasts: VecDeque<Toast>,
}

impl PendingToasts {
    /// La ventana se va a crear o se destruyó: hasta el próximo `ui_ready` se acumula.
    pub(crate) fn not_ready(&self) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ready = false;
    }

    /// Guarda el aviso si la UI no está lista; si lo está, lo devuelve para emitirlo.
    fn hold(&self, toast: &Toast) -> bool {
        let mut pending = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if pending.ready {
            return false;
        }
        if pending.toasts.len() == PENDING_MAX {
            pending.toasts.pop_front();
        }
        pending.toasts.push_back(toast.clone());
        true
    }

    /// La UI ya escucha: entrega lo acumulado.
    pub(crate) fn ready<R: Runtime>(&self, window: &WebviewWindow<R>) {
        let toasts = {
            let mut pending = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            pending.ready = true;
            std::mem::take(&mut pending.toasts)
        };
        for toast in toasts {
            if let Err(error) = window.emit(TOAST, &toast) {
                tracing::warn!(%error, "no se pudo emitir un aviso pendiente");
            }
        }
    }
}

/// Receptor que reenvía a la ventana principal.
#[derive(Debug, Clone)]
pub(crate) struct UiEvents<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> UiEvents<R> {
    pub(crate) fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> EventSink for UiEvents<R> {
    fn emit(&self, event: EngineEvent) {
        if matches!(event, EngineEvent::Status(_) | EngineEvent::Snapshot(_)) {
            tray::refresh_tooltip(&self.app);
        }
        if let EngineEvent::Toast(toast) = &event
            && self
                .app
                .try_state::<PendingToasts>()
                .is_some_and(|pending| pending.hold(toast))
        {
            return;
        }
        let Some(window) = self.app.get_webview_window(window::MAIN_LABEL) else {
            return;
        };
        let result = match &event {
            EngineEvent::Snapshot(s) => window.emit(SNAPSHOT, s),
            EngineEvent::Status(s) => window.emit(STATUS, s),
            EngineEvent::Toast(t) => window.emit(TOAST, t),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "no se pudo emitir un evento");
        }
    }
}
