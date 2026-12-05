//! Biblioteca de presets (`presets.json`): operaciones de edición y presets por defecto.
//!
//! Reglas de los predeterminados (`docs/ARCHITECTURE.md` §6):
//! - «Original» si su contenido coincide con el embebido; si no, «Modificado».
//! - *Restablecer uno* sustituye el contenido y conserva id, posición, favorito y
//!   Application ID.
//! - *Restablecer todos* restablece los existentes y vuelve a crear los borrados; nunca
//!   toca los presets del usuario.
//! - Al cargar, una revisión nueva de un predeterminado se aplica sola si el usuario no lo
//!   había modificado; si lo había modificado, se marca como «actualización disponible».
//!   Un predeterminado nuevo aparece una vez; si el usuario lo borra, no vuelve solo.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::builtin::{self, BuiltinPreset};
use crate::discord::backoff::SplitMix64;
use crate::preset::{Preset, PresetError, PresetId};

/// Documento de la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PresetsDoc {
    /// Versión del esquema.
    pub schema: u32,
    /// Presets en el orden de la biblioteca.
    pub presets: Vec<Preset>,
    /// Claves de predeterminados que ya se ofrecieron alguna vez.
    #[serde(default)]
    pub builtins_seen: Vec<String>,
}

impl Default for PresetsDoc {
    fn default() -> Self {
        Self {
            schema: Self::SCHEMA,
            presets: Vec::new(),
            builtins_seen: Vec::new(),
        }
    }
}

/// Estado de un preset respecto a su predeterminado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum BuiltinStatus {
    /// Creado por el usuario.
    User,
    /// Igual que el predeterminado.
    Original,
    /// Modificado por el usuario.
    Modified,
    /// Modificado, y hay una revisión nueva del predeterminado.
    UpdateAvailable,
}

/// Error de una operación sobre la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryError {
    /// No existe ese preset.
    #[error("el preset no existe")]
    NotFound,
    /// No es un preset por defecto.
    #[error("solo se pueden restablecer los presets por defecto")]
    NotBuiltin,
    /// El nuevo orden no contiene exactamente los mismos presets.
    #[error("el nuevo orden no coincide con la biblioteca")]
    BadOrder,
    /// Datos imposibles.
    #[error(transparent)]
    Invalid(#[from] PresetError),
    /// Demasiados presets.
    #[error("la biblioteca admite como máximo {max} presets")]
    Full {
        /// Máximo.
        max: usize,
    },
}

fn from_builtin(def: &BuiltinPreset, rng: &mut SplitMix64) -> Preset {
    Preset {
        id: PresetId::generate(rng),
        title: def.title.to_owned(),
        tags: def.tags(),
        favorite: false,
        app_id: None,
        builtin: Some(crate::preset::BuiltinRef {
            key: def.key.to_owned(),
            rev: def.rev,
            base: def.fingerprint(),
        }),
        activity: def.activity.clone(),
    }
}

fn apply_builtin(preset: &mut Preset, def: &BuiltinPreset) {
    def.title.clone_into(&mut preset.title);
    preset.tags = def.tags();
    preset.activity = def.activity.clone();
    preset.builtin = Some(crate::preset::BuiltinRef {
        key: def.key.to_owned(),
        rev: def.rev,
        base: def.fingerprint(),
    });
}

impl PresetsDoc {
    /// Versión actual del esquema de `presets.json`.
    pub const SCHEMA: u32 = 1;
    /// Máximo de presets en la biblioteca.
    pub const MAX_PRESETS: usize = 1000;

    /// Biblioteca inicial: todos los predeterminados.
    pub fn with_builtins(rng: &mut SplitMix64) -> Self {
        let mut doc = Self::default();
        doc.sync_builtins(rng);
        doc
    }

    /// Busca un preset.
    pub fn get(&self, id: &PresetId) -> Option<&Preset> {
        self.presets.iter().find(|p| &p.id == id)
    }

    fn index(&self, id: &PresetId) -> Result<usize, LibraryError> {
        self.presets
            .iter()
            .position(|p| &p.id == id)
            .ok_or(LibraryError::NotFound)
    }

    fn ensure_room(&self, extra: usize) -> Result<(), LibraryError> {
        if self.presets.len() + extra > Self::MAX_PRESETS {
            return Err(LibraryError::Full {
                max: Self::MAX_PRESETS,
            });
        }
        Ok(())
    }

    /// Añade un preset del usuario (con id nuevo) al final y devuelve su id.
    pub fn create(
        &mut self,
        mut preset: Preset,
        rng: &mut SplitMix64,
    ) -> Result<PresetId, LibraryError> {
        self.ensure_room(1)?;
        preset.id = self.fresh_id(rng);
        preset.builtin = None;
        preset.check()?;
        let id = preset.id.clone();
        self.presets.push(preset);
        Ok(id)
    }

    /// Id aleatorio que no usa ningún preset de la biblioteca.
    pub(crate) fn fresh_id(&self, rng: &mut SplitMix64) -> PresetId {
        loop {
            let id = PresetId::generate(rng);
            if self.get(&id).is_none() {
                return id;
            }
        }
    }

    /// Sustituye un preset existente. La referencia al predeterminado no la decide quien
    /// llama (no se puede «fabricar» un predeterminado), y el favorito tampoco: tiene su
    /// propia orden y una copia vieja del editor no debe deshacerlo.
    pub fn update(&mut self, mut preset: Preset) -> Result<(), LibraryError> {
        preset.check()?;
        let index = self.index(&preset.id)?;
        let slot = &mut self.presets[index];
        preset.builtin.clone_from(&slot.builtin);
        preset.favorite = slot.favorite;
        *slot = preset;
        Ok(())
    }

    /// Borra un preset y lo devuelve.
    pub fn delete(&mut self, id: &PresetId) -> Result<Preset, LibraryError> {
        let index = self.index(id)?;
        Ok(self.presets.remove(index))
    }

    /// Duplica un preset justo debajo del original (como preset del usuario).
    pub fn duplicate(
        &mut self,
        id: &PresetId,
        copy_suffix: &str,
        rng: &mut SplitMix64,
    ) -> Result<PresetId, LibraryError> {
        self.ensure_room(1)?;
        let index = self.index(id)?;
        let mut copy = self.presets[index].clone();
        copy.id = self.fresh_id(rng);
        copy.builtin = None;
        copy.favorite = false;
        let title = format!("{} {copy_suffix}", copy.title);
        copy.title = title.chars().take(crate::preset::TITLE_MAX).collect();
        let new_id = copy.id.clone();
        self.presets.insert(index + 1, copy);
        Ok(new_id)
    }

    /// Reordena: `order` debe contener exactamente los ids actuales.
    pub fn reorder(&mut self, order: &[PresetId]) -> Result<(), LibraryError> {
        if order.len() != self.presets.len() {
            return Err(LibraryError::BadOrder);
        }
        let mut reordered = Vec::with_capacity(order.len());
        for id in order {
            let index = self
                .presets
                .iter()
                .position(|p| &p.id == id)
                .ok_or(LibraryError::BadOrder)?;
            reordered.push(self.presets.swap_remove(index));
        }
        self.presets = reordered;
        Ok(())
    }

    /// Marca o desmarca como favorito.
    pub fn set_favorite(&mut self, id: &PresetId, favorite: bool) -> Result<(), LibraryError> {
        let index = self.index(id)?;
        self.presets[index].favorite = favorite;
        Ok(())
    }

    /// Estado de un preset respecto a su predeterminado.
    pub fn status(&self, preset: &Preset) -> BuiltinStatus {
        let Some(reference) = &preset.builtin else {
            return BuiltinStatus::User;
        };
        let Some(def) = builtin::find(&reference.key) else {
            // El predeterminado ya no existe en esta versión: se trata como del usuario.
            return BuiltinStatus::User;
        };
        let current = preset.fingerprint();
        if current == def.fingerprint() {
            BuiltinStatus::Original
        } else if def.rev > reference.rev {
            BuiltinStatus::UpdateAvailable
        } else {
            BuiltinStatus::Modified
        }
    }

    /// Restablece un predeterminado a su contenido embebido.
    pub fn reset(&mut self, id: &PresetId) -> Result<(), LibraryError> {
        let index = self.index(id)?;
        let key = self.presets[index]
            .builtin
            .as_ref()
            .map(|b| b.key.clone())
            .ok_or(LibraryError::NotBuiltin)?;
        let def = builtin::find(&key).ok_or(LibraryError::NotBuiltin)?;
        apply_builtin(&mut self.presets[index], &def);
        Ok(())
    }

    /// Restablece todos los predeterminados y vuelve a crear los borrados (al final).
    /// Devuelve cuántos se recrearon.
    pub fn reset_all_builtins(&mut self, rng: &mut SplitMix64) -> usize {
        let defs = builtin::builtins();
        let mut recreated = 0;
        for def in &defs {
            let existing = self
                .presets
                .iter_mut()
                .filter(|p| p.builtin.as_ref().is_some_and(|b| b.key == def.key));
            let mut found = false;
            for preset in existing {
                apply_builtin(preset, def);
                found = true;
            }
            if !found && self.presets.len() < Self::MAX_PRESETS {
                self.presets.push(from_builtin(def, rng));
                recreated += 1;
            }
            if !self.builtins_seen.iter().any(|k| k == def.key) {
                self.builtins_seen.push(def.key.to_owned());
            }
        }
        recreated
    }

    /// Al cargar: añade los predeterminados nunca vistos y actualiza los no modificados
    /// cuya revisión embebida es más nueva. Devuelve los títulos actualizados solos.
    pub fn sync_builtins(&mut self, rng: &mut SplitMix64) -> Vec<String> {
        let mut updated = Vec::new();
        for def in builtin::builtins() {
            for preset in &mut self.presets {
                let Some(reference) = &preset.builtin else {
                    continue;
                };
                if reference.key != def.key || reference.rev >= def.rev {
                    continue;
                }
                if preset.fingerprint() == reference.base {
                    apply_builtin(preset, &def);
                    updated.push(preset.title.clone());
                }
            }
            if !self.builtins_seen.iter().any(|k| k == def.key) {
                self.builtins_seen.push(def.key.to_owned());
                if self.presets.len() < Self::MAX_PRESETS {
                    self.presets.push(from_builtin(&def, rng));
                }
            }
        }
        updated
    }

    /// Corrige lo que no debería ocurrir en un archivo editado a mano: ids repetidos
    /// (se regeneran) y presets imposibles (se descartan). Devuelve avisos.
    pub fn sanitize(&mut self, rng: &mut SplitMix64) -> Vec<String> {
        let mut notices = Vec::new();
        let before = self.presets.len();
        self.presets.retain(|p| p.check().is_ok());
        let dropped = before - self.presets.len();
        if dropped > 0 {
            notices.push(format!(
                "{dropped} preset(s) con datos imposibles descartados"
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for preset in &mut self.presets {
            while !seen.insert(preset.id.clone()) {
                preset.id = PresetId::generate(rng);
                notices.push(format!("id repetido regenerado en «{}»", preset.title));
            }
        }
        self.presets.truncate(Self::MAX_PRESETS);
        notices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{ActivityTemplate, Field};
    use proptest::prelude::*;

    fn rng() -> SplitMix64 {
        SplitMix64::new(42)
    }

    fn user(title: &str) -> Preset {
        Preset {
            id: PresetId::try_from("p_tmp".to_owned()).unwrap(),
            title: title.into(),
            tags: Vec::new(),
            favorite: false,
            app_id: None,
            builtin: None,
            activity: ActivityTemplate::default(),
        }
    }

    #[test]
    fn starts_with_every_builtin_as_original() {
        let doc = PresetsDoc::with_builtins(&mut rng());
        assert_eq!(doc.presets.len(), builtin::builtins().len());
        assert_eq!(doc.builtins_seen.len(), doc.presets.len());
        for p in &doc.presets {
            assert_eq!(doc.status(p), BuiltinStatus::Original);
        }
    }

    #[test]
    fn crud_operations() {
        let mut r = rng();
        let mut doc = PresetsDoc::default();
        let a = doc.create(user("A"), &mut r).unwrap();
        let b = doc.create(user("B"), &mut r).unwrap();
        assert_ne!(a, b);
        assert_eq!(doc.status(doc.get(&a).unwrap()), BuiltinStatus::User);

        let mut edited = doc.get(&a).unwrap().clone();
        edited.title = "A2".into();
        doc.update(edited).unwrap();
        assert_eq!(doc.get(&a).unwrap().title, "A2");

        let c = doc.duplicate(&a, "(copia)", &mut r).unwrap();
        assert_eq!(doc.presets[1].id, c);
        assert_eq!(doc.presets[1].title, "A2 (copia)");

        doc.reorder(&[b.clone(), c.clone(), a.clone()]).unwrap();
        assert_eq!(doc.presets[0].id, b);
        assert_eq!(
            doc.reorder(std::slice::from_ref(&b)),
            Err(LibraryError::BadOrder)
        );
        assert_eq!(
            doc.reorder(&[b.clone(), b.clone(), a.clone()]),
            Err(LibraryError::BadOrder)
        );

        doc.set_favorite(&c, true).unwrap();
        assert!(doc.get(&c).unwrap().favorite);
        assert_eq!(doc.delete(&c).unwrap().id, c);
        assert_eq!(doc.delete(&c), Err(LibraryError::NotFound));
        assert_eq!(doc.reset(&a), Err(LibraryError::NotBuiltin));

        let mut bad = user("");
        bad.id = a.clone();
        assert!(matches!(doc.update(bad), Err(LibraryError::Invalid(_))));
    }

    #[test]
    fn update_keeps_the_favorite_flag() {
        let mut doc = PresetsDoc::with_builtins(&mut rng());
        let id = doc.presets[0].id.clone();
        let stale = doc.presets[0].clone();
        doc.set_favorite(&id, true).unwrap();
        doc.update(stale).unwrap();
        assert!(doc.get(&id).unwrap().favorite);
    }

    #[test]
    fn update_cannot_forge_a_builtin() {
        let mut doc = PresetsDoc::with_builtins(&mut rng());
        let mut r = rng();
        let id = doc.create(user("Mío"), &mut r).unwrap();
        let mut forged = doc.get(&id).unwrap().clone();
        forged.builtin = doc.presets[0].builtin.clone();
        doc.update(forged).unwrap();
        assert!(doc.get(&id).unwrap().builtin.is_none());
    }

    #[test]
    fn modified_builtins_reset_keeping_identity() {
        let mut doc = PresetsDoc::with_builtins(&mut rng());
        let mut p = doc.presets[0].clone();
        p.activity.details = Field::on("Otra cosa".into());
        p.app_id = Some("1234567890123456789".into());
        doc.update(p.clone()).unwrap();
        doc.set_favorite(&p.id, true).unwrap();
        assert_eq!(doc.status(&doc.presets[0]), BuiltinStatus::Modified);

        doc.reset(&p.id).unwrap();
        let after = &doc.presets[0];
        assert_eq!(doc.status(after), BuiltinStatus::Original);
        assert_eq!(after.id, p.id);
        assert!(after.favorite);
        assert_eq!(after.app_id, p.app_id);
    }

    #[test]
    fn reset_all_recreates_deleted_builtins_and_keeps_user_presets() {
        let mut r = rng();
        let mut doc = PresetsDoc::with_builtins(&mut r);
        let mine = doc.create(user("Mío"), &mut r).unwrap();
        let gone = doc.presets[1].id.clone();
        doc.delete(&gone).unwrap();
        let mut edited = doc.presets[0].clone();
        edited.title = "Cambiado".into();
        doc.update(edited).unwrap();

        // Un predeterminado borrado no vuelve solo al cargar.
        assert_eq!(doc.sync_builtins(&mut r), Vec::<String>::new());
        assert_eq!(doc.presets.len(), builtin::builtins().len());

        assert_eq!(doc.reset_all_builtins(&mut r), 1);
        assert_eq!(doc.presets.len(), builtin::builtins().len() + 1);
        assert_eq!(doc.get(&mine).unwrap().title, "Mío");
        assert!(
            doc.presets
                .iter()
                .filter(|p| p.builtin.is_some())
                .all(|p| doc.status(p) == BuiltinStatus::Original)
        );
    }

    #[test]
    fn new_revisions_update_only_unmodified_builtins() {
        let mut r = rng();
        let mut doc = PresetsDoc::with_builtins(&mut r);
        // Simula presets creados con una revisión anterior (rev 0) del contenido actual.
        for p in &mut doc.presets {
            let b = p.builtin.as_mut().unwrap();
            b.rev = 0;
        }
        let mut modified = doc.presets[1].clone();
        modified.title = "Mi GTA".into();
        doc.update(modified.clone()).unwrap();
        assert_eq!(doc.status(&doc.presets[1]), BuiltinStatus::UpdateAvailable);

        let updated = doc.sync_builtins(&mut r);
        assert_eq!(updated.len(), builtin::builtins().len() - 1);
        assert_eq!(doc.presets[1].title, "Mi GTA");
        assert_eq!(doc.presets[1].builtin.as_ref().unwrap().rev, 0);
        assert_eq!(
            doc.presets[0].builtin.as_ref().unwrap().rev,
            builtin::builtins()[0].rev
        );
    }

    #[test]
    fn unknown_builtin_keys_are_treated_as_user_presets() {
        let mut doc = PresetsDoc::with_builtins(&mut rng());
        doc.presets[0].builtin.as_mut().unwrap().key = "retirado".into();
        assert_eq!(doc.status(&doc.presets[0]), BuiltinStatus::User);
        assert_eq!(
            doc.reset(&doc.presets[0].id.clone()),
            Err(LibraryError::NotBuiltin)
        );
    }

    #[test]
    fn sanitize_fixes_duplicates_and_drops_impossible_presets() {
        let mut r = rng();
        let mut doc = PresetsDoc::default();
        doc.presets.push(user("A"));
        doc.presets.push(user("B"));
        doc.presets.push(user(""));
        let notices = doc.sanitize(&mut r);
        assert_eq!(notices.len(), 2);
        assert_eq!(doc.presets.len(), 2);
        assert_ne!(doc.presets[0].id, doc.presets[1].id);
    }

    #[test]
    fn the_library_has_a_size_limit() {
        let mut r = rng();
        let mut doc = PresetsDoc::default();
        for _ in 0..PresetsDoc::MAX_PRESETS {
            doc.create(user("x"), &mut r).unwrap();
        }
        assert!(matches!(
            doc.create(user("x"), &mut r),
            Err(LibraryError::Full { .. })
        ));
        let first = doc.presets[0].id.clone();
        assert!(matches!(
            doc.duplicate(&first, "(copia)", &mut r),
            Err(LibraryError::Full { .. })
        ));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(300))]

        /// Restablecer los predeterminados nunca toca los presets del usuario, sea cual sea
        /// la secuencia de ediciones previas.
        #[test]
        fn resetting_builtins_never_touches_user_presets(
            ops in prop::collection::vec((0u8..5, 0usize..40, "[a-zA-Z ]{1,20}"), 0..60),
            seed in any::<u64>(),
        ) {
            let mut r = SplitMix64::new(seed);
            let mut doc = PresetsDoc::with_builtins(&mut r);
            for (op, pick, text) in ops {
                let len = doc.presets.len();
                let target = (len > 0).then(|| doc.presets[pick % len].id.clone());
                match (op, target) {
                    (0, _) => { let _ = doc.create(user(&text), &mut r); }
                    (1, Some(id)) => {
                        let mut p = doc.get(&id).unwrap().clone();
                        p.title = text;
                        let _ = doc.update(p);
                    }
                    (2, Some(id)) => { let _ = doc.delete(&id); }
                    (3, Some(id)) => { let _ = doc.duplicate(&id, "(copia)", &mut r); }
                    (4, Some(id)) => { let _ = doc.set_favorite(&id, true); }
                    _ => {}
                }
            }
            let users_before: Vec<Preset> =
                doc.presets.iter().filter(|p| p.builtin.is_none()).cloned().collect();
            doc.reset_all_builtins(&mut r);
            let users_after: Vec<Preset> =
                doc.presets.iter().filter(|p| p.builtin.is_none()).cloned().collect();
            prop_assert_eq!(users_before, users_after);
            for def in builtin::builtins() {
                prop_assert!(doc.presets.iter().any(|p| p.builtin.as_ref().is_some_and(|b| b.key == def.key)));
            }
        }
    }
}
