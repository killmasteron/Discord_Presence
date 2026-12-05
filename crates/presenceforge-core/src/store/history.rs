//! Deshacer/rehacer con instantáneas acotadas (`docs/ARCHITECTURE.md` §6).
//!
//! Se guarda el documento **anterior** a cada cambio (compartido con `Arc`, así que el
//! coste es un puntero si nada cambió). Las ediciones del mismo campo separadas por menos
//! de un segundo se funden en un solo paso.

use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Debug)]
struct Entry<T> {
    state: Arc<T>,
    key: Option<String>,
    at_ms: i64,
}

/// Historial de deshacer/rehacer.
#[derive(Debug)]
pub struct History<T> {
    undo: VecDeque<Entry<T>>,
    redo: Vec<Arc<T>>,
    cap: usize,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self::new(Self::CAP)
    }
}

impl<T> History<T> {
    /// Pasos que se recuerdan.
    pub const CAP: usize = 50;
    /// Ventana para fundir ediciones del mismo campo.
    pub const MERGE_MS: i64 = 1000;

    /// Historial vacío con capacidad `cap` (mínimo 1).
    pub fn new(cap: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            cap: cap.max(1),
        }
    }

    /// Registra el estado **anterior** a un cambio. `key` identifica el campo editado
    /// (p. ej. `p_…/details`) para fundir ediciones seguidas; `None` nunca se funde.
    pub fn record(&mut self, before: Arc<T>, key: Option<&str>, now_ms: i64) {
        self.redo.clear();
        if let (Some(key), Some(last)) = (key, self.undo.back_mut())
            && last.key.as_deref() == Some(key)
            && now_ms.saturating_sub(last.at_ms) < Self::MERGE_MS
        {
            last.at_ms = now_ms;
            return;
        }
        self.undo.push_back(Entry {
            state: before,
            key: key.map(str::to_owned),
            at_ms: now_ms,
        });
        while self.undo.len() > self.cap {
            self.undo.pop_front();
        }
    }

    /// Deshace: devuelve el estado al que volver y guarda `current` para rehacer.
    pub fn undo(&mut self, current: Arc<T>) -> Option<Arc<T>> {
        let entry = self.undo.pop_back()?;
        self.redo.push(current);
        Some(entry.state)
    }

    /// Rehace: devuelve el estado al que avanzar y guarda `current` para deshacer.
    pub fn redo(&mut self, current: Arc<T>) -> Option<Arc<T>> {
        let state = self.redo.pop()?;
        self.undo.push_back(Entry {
            state: current,
            key: None,
            at_ms: i64::MIN,
        });
        Some(state)
    }

    /// ¿Hay algo que deshacer?
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// ¿Hay algo que rehacer?
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Olvida todo (p. ej. tras recargar desde disco).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_walk_the_states() {
        let mut h = History::default();
        let mut doc = Arc::new(0);
        for (i, next) in [1, 2, 3].into_iter().enumerate() {
            h.record(Arc::clone(&doc), None, i64::try_from(i).unwrap() * 5000);
            doc = Arc::new(next);
        }
        assert!(h.can_undo() && !h.can_redo());
        doc = h.undo(doc).unwrap();
        assert_eq!(*doc, 2);
        doc = h.undo(doc).unwrap();
        assert_eq!(*doc, 1);
        doc = h.redo(doc).unwrap();
        assert_eq!(*doc, 2);
        // Un cambio nuevo borra lo que se podía rehacer.
        h.record(Arc::clone(&doc), None, 99_000);
        assert!(!h.can_redo());
        assert!(h.redo(doc).is_none());
    }

    #[test]
    fn quick_edits_of_the_same_field_merge() {
        let mut h = History::default();
        h.record(Arc::new("a"), Some("t/details"), 0);
        h.record(Arc::new("ab"), Some("t/details"), 400);
        h.record(Arc::new("abc"), Some("t/details"), 900);
        h.record(Arc::new("abcd"), Some("t/state"), 950);
        h.record(Arc::new("abcde"), Some("t/state"), 3000);
        assert_eq!(*h.undo(Arc::new("now")).unwrap(), "abcde");
        assert_eq!(*h.undo(Arc::new("x")).unwrap(), "abcd");
        assert_eq!(*h.undo(Arc::new("y")).unwrap(), "a");
        assert!(h.undo(Arc::new("z")).is_none());
    }

    #[test]
    fn capacity_is_bounded() {
        let mut h = History::new(3);
        for i in 0..10 {
            h.record(Arc::new(i), None, i * 10_000);
        }
        let mut current = Arc::new(10);
        let mut seen = Vec::new();
        while let Some(prev) = h.undo(current) {
            seen.push(*prev);
            current = prev;
        }
        assert_eq!(seen, [9, 8, 7]);
        h.clear();
        assert!(!h.can_undo() && !h.can_redo());
        assert!(!History::<u8>::new(0).can_undo());
    }
}
