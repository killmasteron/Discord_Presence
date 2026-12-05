//! Automatización pura: precedencia, horarios, rotación y reglas por proceso
//! (`docs/ARCHITECTURE.md` §5.1–5.2). Sin E/S ni reloj: todo recibe «ahora» como
//! argumento, así que se prueba con tablas y propiedades.

use serde::Serialize;

use crate::config::{Mode, ProcessRule, Rotation, RotationOrder, ScheduleRule};
use crate::discord::backoff::SplitMix64;
use crate::preset::PresetId;
use crate::time::LocalInstant;

/// Por qué está activo un preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Source {
    /// Lo activó el usuario.
    Manual,
    /// Regla por proceso.
    Process,
    /// Horario.
    Schedule,
    /// Rotación.
    Rotation,
}

/// Candidatos de cada fuente (solo presets que existen).
#[derive(Debug, Clone, Copy, Default)]
pub struct Candidates<'a> {
    /// Preset activado a mano.
    pub manual: Option<&'a PresetId>,
    /// Regla por proceso confirmada.
    pub process: Option<&'a PresetId>,
    /// Horario activo.
    pub schedule: Option<&'a PresetId>,
    /// Preset actual de la rotación.
    pub rotation: Option<&'a PresetId>,
}

/// Preset efectivo: pausa → nada; Manual → el activado a mano; Automático → proceso >
/// horario > rotación.
pub fn resolve(mode: Mode, paused: bool, c: Candidates<'_>) -> Option<(PresetId, Source)> {
    if paused {
        return None;
    }
    let pick = |id: Option<&PresetId>, source| id.map(|id| (id.clone(), source));
    match mode {
        Mode::Manual => pick(c.manual, Source::Manual),
        Mode::Automatic => pick(c.process, Source::Process)
            .or_else(|| pick(c.schedule, Source::Schedule))
            .or_else(|| pick(c.rotation, Source::Rotation)),
    }
}

/// ¿Está activa la regla en ese día ISO (1–7) y minuto local?
pub fn schedule_rule_active(rule: &ScheduleRule, weekday: u32, minute: u32) -> bool {
    if !rule.enabled {
        return false;
    }
    let has = |day: u32| rule.days.iter().any(|&d| u32::from(d) == day);
    let yesterday = if weekday == 1 { 7 } else { weekday - 1 };
    let (start, end) = (u32::from(rule.start_minute), u32::from(rule.end_minute));
    match start.cmp(&end) {
        // Inicio = fin: todo el día.
        std::cmp::Ordering::Equal => has(weekday),
        std::cmp::Ordering::Less => has(weekday) && (start..end).contains(&minute),
        // Cruza la medianoche: la parte de después de medianoche pertenece al día anterior.
        std::cmp::Ordering::Greater => {
            (has(weekday) && minute >= start) || (has(yesterday) && minute < end)
        }
    }
}

/// Primera regla activa (los solapes se resuelven por el orden de la lista).
pub fn active_schedule(
    rules: &[ScheduleRule],
    now: LocalInstant,
    exists: impl Fn(&PresetId) -> bool,
) -> Option<&ScheduleRule> {
    let civil = now.civil();
    let minute = civil.hour * 60 + civil.minute;
    rules
        .iter()
        .find(|r| schedule_rule_active(r, civil.weekday, minute) && exists(&r.preset))
}

/// Estado de la rotación.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RotationState {
    current: Option<PresetId>,
    next_at: Option<i64>,
}

impl RotationState {
    /// Preset actual.
    pub fn current(&self) -> Option<&PresetId> {
        self.current.as_ref()
    }

    /// Siguiente cambio previsto (ms UTC).
    pub fn next_at(&self) -> Option<i64> {
        self.next_at
    }

    /// Olvida la rotación.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Avanza si toca (o si el actual ya no vale) y devuelve el preset actual.
    pub fn tick(
        &mut self,
        rotation: &Rotation,
        exists: impl Fn(&PresetId) -> bool,
        now_ms: i64,
        rng: &mut SplitMix64,
    ) -> Option<&PresetId> {
        let list: Vec<&PresetId> = rotation.presets.iter().filter(|p| exists(p)).collect();
        if !rotation.enabled || list.is_empty() {
            self.reset();
            return None;
        }
        let interval = i64::from(
            rotation
                .interval_secs
                .clamp(Rotation::MIN_INTERVAL_SECS, Rotation::MAX_INTERVAL_SECS),
        ) * 1000;
        let still_valid = self.current.as_ref().is_some_and(|c| list.contains(&c));
        let due = self.next_at.is_none_or(|at| now_ms >= at);
        if !still_valid || due {
            self.current = Some(pick_next(&list, self.current.as_ref(), rotation.order, rng));
            self.next_at = Some(now_ms + interval);
        } else if let Some(at) = self.next_at {
            // Si el intervalo se acortó, no esperar más de lo nuevo.
            self.next_at = Some(at.min(now_ms + interval));
        }
        self.current.as_ref()
    }

    /// Fuerza el paso al siguiente («siguiente preset»).
    pub fn advance(
        &mut self,
        rotation: &Rotation,
        exists: impl Fn(&PresetId) -> bool,
        now_ms: i64,
        rng: &mut SplitMix64,
    ) -> Option<&PresetId> {
        self.next_at = Some(now_ms);
        self.tick(rotation, exists, now_ms, rng)
    }
}

fn pick_next(
    list: &[&PresetId],
    current: Option<&PresetId>,
    order: RotationOrder,
    rng: &mut SplitMix64,
) -> PresetId {
    let position = current.and_then(|c| list.iter().position(|p| *p == c));
    let len = list.len();
    let index = match (order, position) {
        (RotationOrder::Sequential, Some(i)) => (i + 1) % len,
        (RotationOrder::Sequential, None) => 0,
        (RotationOrder::Random, _) if len == 1 => 0,
        (RotationOrder::Random, current) => {
            // Aleatorio sin repetir el anterior: se elige entre los demás.
            let others = len - usize::from(current.is_some());
            let n = u64::try_from(others).unwrap_or(1);
            let mut pick = usize::try_from(rng.next_u64() % n).unwrap_or(0);
            if let Some(c) = current
                && pick >= c
            {
                pick += 1;
            }
            pick
        }
    };
    list[index].clone()
}

/// Nombre de ejecutable normalizado (solo el archivo, en minúsculas).
pub fn exe_key(name: &str) -> String {
    let file = name.rsplit(['\\', '/']).next().unwrap_or(name);
    file.trim().to_lowercase()
}

/// Primera regla activa cuyo ejecutable está en la lista.
pub fn matching_process_rule<'a, S: std::hash::BuildHasher>(
    rules: &'a [ProcessRule],
    running: &std::collections::HashSet<String, S>,
    exists: impl Fn(&PresetId) -> bool,
) -> Option<&'a ProcessRule> {
    rules
        .iter()
        .find(|r| r.enabled && running.contains(&exe_key(&r.exe)) && exists(&r.preset))
}

/// Antirrebote de las reglas por proceso: un cambio se confirma tras verlo en dos
/// lecturas seguidas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessWatcher {
    confirmed: Option<PresetId>,
    /// Última lectura distinta de la confirmada (si `has_pending`).
    pending: Option<PresetId>,
    has_pending: bool,
}

impl ProcessWatcher {
    /// Lecturas iguales necesarias para cambiar.
    pub const CONFIRMATIONS: u8 = 2;

    /// Resultado confirmado.
    pub fn confirmed(&self) -> Option<&PresetId> {
        self.confirmed.as_ref()
    }

    /// Registra una lectura; devuelve `true` si cambió el confirmado.
    pub fn observe(&mut self, seen: Option<PresetId>) -> bool {
        if seen == self.confirmed {
            self.has_pending = false;
            return false;
        }
        if self.has_pending && self.pending == seen {
            self.confirmed = seen;
            self.has_pending = false;
            return true;
        }
        self.pending = seen;
        self.has_pending = true;
        false
    }

    /// Sin reglas: olvida todo de inmediato.
    pub fn reset(&mut self) -> bool {
        let changed = self.confirmed.is_some();
        *self = Self::default();
        changed
    }
}

/// Siguiente frontera de minuto (para reevaluar horarios), como mucho 60 s después.
pub fn next_minute_boundary(now_ms: i64) -> i64 {
    (now_ms.div_euclid(60_000) + 1) * 60_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::FixedOffset;
    use proptest::prelude::*;
    use std::collections::HashSet;

    fn id(n: u8) -> PresetId {
        PresetId::try_from(format!("p_{n}")).unwrap()
    }

    type Case<'a> = (Mode, bool, Candidates<'a>, Option<(PresetId, Source)>);

    #[test]
    fn precedence_table() {
        let (m, p, s, r) = (id(1), id(2), id(3), id(4));
        let all = Candidates {
            manual: Some(&m),
            process: Some(&p),
            schedule: Some(&s),
            rotation: Some(&r),
        };
        let cases: Vec<Case<'_>> = vec![
            (Mode::Manual, false, all, Some((m.clone(), Source::Manual))),
            (Mode::Manual, true, all, None),
            (
                Mode::Manual,
                false,
                Candidates {
                    manual: None,
                    ..all
                },
                None,
            ),
            (
                Mode::Automatic,
                false,
                all,
                Some((p.clone(), Source::Process)),
            ),
            (
                Mode::Automatic,
                false,
                Candidates {
                    process: None,
                    ..all
                },
                Some((s.clone(), Source::Schedule)),
            ),
            (
                Mode::Automatic,
                false,
                Candidates {
                    process: None,
                    schedule: None,
                    ..all
                },
                Some((r.clone(), Source::Rotation)),
            ),
            (
                Mode::Automatic,
                false,
                Candidates {
                    manual: Some(&m),
                    ..Candidates::default()
                },
                None,
            ),
            (Mode::Automatic, true, all, None),
        ];
        for (mode, paused, c, expected) in cases {
            assert_eq!(resolve(mode, paused, c), expected, "{mode:?} {paused}");
        }
    }

    fn rule(days: &[u8], start: u16, end: u16) -> ScheduleRule {
        ScheduleRule {
            id: "r".into(),
            enabled: true,
            preset: id(1),
            days: days.to_vec(),
            start_minute: start,
            end_minute: end,
        }
    }

    #[test]
    fn schedule_rules_handle_midnight_and_whole_days() {
        // Lunes a viernes, 9:00–17:00.
        let office = rule(&[1, 2, 3, 4, 5], 9 * 60, 17 * 60);
        assert!(schedule_rule_active(&office, 1, 9 * 60));
        assert!(schedule_rule_active(&office, 5, 17 * 60 - 1));
        assert!(!schedule_rule_active(&office, 5, 17 * 60));
        assert!(!schedule_rule_active(&office, 6, 10 * 60));
        // Viernes 22:00 → 02:00: incluye la madrugada del sábado, no la del viernes.
        let night = rule(&[5], 22 * 60, 2 * 60);
        assert!(schedule_rule_active(&night, 5, 23 * 60));
        assert!(schedule_rule_active(&night, 6, 60));
        assert!(!schedule_rule_active(&night, 5, 60));
        assert!(!schedule_rule_active(&night, 6, 23 * 60));
        // Domingo → lunes cruza la semana.
        let sunday = rule(&[7], 23 * 60, 60);
        assert!(schedule_rule_active(&sunday, 1, 30));
        // Inicio = fin: todo el día.
        let all_day = rule(&[3], 0, 0);
        assert!(schedule_rule_active(&all_day, 3, 0) && schedule_rule_active(&all_day, 3, 1439));
        assert!(!schedule_rule_active(&all_day, 4, 0));
        let mut off = office.clone();
        off.enabled = false;
        assert!(!schedule_rule_active(&off, 1, 10 * 60));
    }

    #[test]
    fn overlapping_schedules_use_list_order_and_local_time() {
        let mut first = rule(&[6], 14 * 60, 15 * 60);
        first.preset = id(1);
        let mut second = rule(&[6], 0, 0);
        second.preset = id(2);
        let rules = [first, second];
        // Sábado 2026-12-05 14:37 UTC.
        let now = LocalInstant::new(1_796_481_432_000, &FixedOffset(0));
        assert_eq!(
            active_schedule(&rules, now, |_| true).unwrap().preset,
            id(1)
        );
        // Con +60 min ya son las 15:37: solo la segunda.
        let later = LocalInstant::new(1_796_481_432_000, &FixedOffset(60));
        assert_eq!(
            active_schedule(&rules, later, |_| true).unwrap().preset,
            id(2)
        );
        // Si el preset ya no existe, la regla no cuenta.
        assert_eq!(
            active_schedule(&rules, now, |p| *p != id(1))
                .unwrap()
                .preset,
            id(2)
        );
        // Con +10 h es domingo: ninguna.
        let sunday = LocalInstant::new(1_796_481_432_000, &FixedOffset(600));
        assert!(active_schedule(&rules, sunday, |_| true).is_none());
    }

    fn rotation(order: RotationOrder, ids: &[u8]) -> Rotation {
        Rotation {
            enabled: true,
            presets: ids.iter().map(|&n| id(n)).collect(),
            interval_secs: 60,
            order,
        }
    }

    #[test]
    fn sequential_rotation_cycles_on_time() {
        let rot = rotation(RotationOrder::Sequential, &[1, 2, 3]);
        let mut st = RotationState::default();
        let mut rng = SplitMix64::new(1);
        let mut seen = Vec::new();
        for t in [0, 30_000, 60_000, 119_999, 120_000, 180_000] {
            seen.push(st.tick(&rot, |_| true, t, &mut rng).cloned().unwrap());
        }
        assert_eq!(seen, [id(1), id(1), id(2), id(2), id(3), id(1)]);
        assert_eq!(st.next_at(), Some(240_000));
        // «Siguiente» adelanta y reinicia el intervalo.
        assert_eq!(st.advance(&rot, |_| true, 200_000, &mut rng), Some(&id(2)));
        assert_eq!(st.next_at(), Some(260_000));
        // Un preset borrado se salta.
        assert_eq!(
            st.tick(&rot, |p| *p != id(2), 210_000, &mut rng),
            Some(&id(1))
        );
        let mut off = rot.clone();
        off.enabled = false;
        assert!(st.tick(&off, |_| true, 0, &mut rng).is_none());
        assert_eq!(st, RotationState::default());
    }

    #[test]
    fn shortened_interval_applies_immediately() {
        let mut rot = rotation(RotationOrder::Sequential, &[1, 2]);
        rot.interval_secs = 3600;
        let mut st = RotationState::default();
        let mut rng = SplitMix64::new(1);
        st.tick(&rot, |_| true, 0, &mut rng);
        rot.interval_secs = 60;
        st.tick(&rot, |_| true, 10_000, &mut rng);
        assert_eq!(st.next_at(), Some(70_000));
        // Nunca por debajo del mínimo.
        rot.interval_secs = 1;
        st.reset();
        st.tick(&rot, |_| true, 0, &mut rng);
        assert_eq!(st.next_at(), Some(30_000));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn random_rotation_never_repeats_and_covers_all(seed in any::<u64>(), n in 2u8..6) {
            let ids: Vec<u8> = (1..=n).collect();
            let rot = rotation(RotationOrder::Random, &ids);
            let mut st = RotationState::default();
            let mut rng = SplitMix64::new(seed);
            let mut prev: Option<PresetId> = None;
            let mut seen = HashSet::new();
            for step in 0..200i64 {
                let cur = st.advance(&rot, |_| true, step * 60_000, &mut rng).cloned().unwrap();
                prop_assert!(prev.as_ref() != Some(&cur));
                seen.insert(cur.clone());
                prev = Some(cur);
            }
            prop_assert_eq!(seen.len(), usize::from(n));
        }

        #[test]
        fn schedule_never_panics(days in proptest::collection::vec(0u8..9, 0..8),
                                 start in 0u16..1440, end in 0u16..1440,
                                 wd in 1u32..=7, minute in 0u32..1440) {
            let _ = schedule_rule_active(&rule(&days, start, end), wd, minute);
        }
    }

    #[test]
    fn process_rules_match_case_insensitively_in_order() {
        let rules = vec![
            ProcessRule {
                id: "a".into(),
                enabled: true,
                exe: "C:\\Games\\GTA6.exe".into(),
                preset: id(1),
            },
            ProcessRule {
                id: "b".into(),
                enabled: true,
                exe: "code.exe".into(),
                preset: id(2),
            },
        ];
        let running: HashSet<String> = ["Code.exe", "gta6.EXE"]
            .iter()
            .map(|n| exe_key(n))
            .collect();
        assert_eq!(
            matching_process_rule(&rules, &running, |_| true)
                .unwrap()
                .preset,
            id(1)
        );
        assert_eq!(
            matching_process_rule(&rules, &running, |p| *p != id(1))
                .unwrap()
                .preset,
            id(2)
        );
        assert!(matching_process_rule(&rules, &HashSet::new(), |_| true).is_none());
    }

    #[test]
    fn process_watcher_needs_two_readings() {
        let mut w = ProcessWatcher::default();
        assert!(!w.observe(Some(id(1))));
        assert_eq!(w.confirmed(), None);
        assert!(w.observe(Some(id(1))));
        assert_eq!(w.confirmed(), Some(&id(1)));
        // Un parpadeo (desaparece una lectura) no cambia nada.
        assert!(!w.observe(None));
        assert!(!w.observe(Some(id(1))));
        assert_eq!(w.confirmed(), Some(&id(1)));
        // Cambio real: dos lecturas.
        assert!(!w.observe(Some(id(2))));
        assert!(w.observe(Some(id(2))));
        assert!(w.reset());
        assert!(!w.reset());
    }
}
