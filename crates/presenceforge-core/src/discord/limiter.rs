//! Limitador de frecuencia de `SET_ACTIVITY`, en el núcleo (`docs/DECISIONS.md` D-008).
//!
//! - **Ventana deslizante**: como máximo `N` envíos en *cualquier* intervalo de `W`
//!   (3 en 20 s por defecto, por debajo del límite documentado de 5/20 s).
//! - **Espaciado mínimo** entre dos envíos cualesquiera (5 s).
//! - **Prioridad de fondo** (rotación, plantillas, horarios, procesos): además, ≥ 15 s
//!   desde el último envío, sea del tipo que sea.
//! - **Backoff ante rate limit**: 60 s → 2 → 4 → 8 min, como máximo 10 min; se reinicia
//!   con el primer envío aceptado.
//!
//! Los valores de D-008 son un **suelo de seguridad**: la configuración solo puede
//! endurecerse, nunca relajarse. El *coalescing* y la deduplicación viven en el actor
//! cliente (`client.rs`), que solo guarda un estado deseado.
//!
//! El limitador es puro: recibe el instante actual, así que se prueba con tiempo
//! simulado.

use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

use super::later;

/// Duración máxima admitida en cualquier parámetro (acota las sumas de instantes).
pub const MAX_DURATION: Duration = Duration::from_secs(3600);

/// Prioridad de un envío. `Interactive > Background`, de modo que `max` combina dos
/// peticiones pendientes conservando la más urgente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Priority {
    /// Cambios automáticos: rotación, plantillas, horarios y reglas por proceso.
    #[default]
    Background,
    /// Acciones del usuario: activar, cambiar o editar.
    Interactive,
}

/// Parámetros del limitador. `Default` da los valores de D-008; los métodos `with_*`
/// solo aceptan valores **más estrictos** (los más laxos se ignoran).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimiterConfig {
    window: Duration,
    max_per_window: usize,
    min_spacing: Duration,
    background_spacing: Duration,
    rate_limit_backoff: Duration,
    rate_limit_backoff_max: Duration,
}

impl LimiterConfig {
    /// Ventana deslizante de D-008.
    pub const WINDOW: Duration = Duration::from_secs(20);
    /// Envíos máximos por ventana de D-008.
    pub const MAX_PER_WINDOW: usize = 3;
    /// Espaciado mínimo de D-008.
    pub const MIN_SPACING: Duration = Duration::from_secs(5);
    /// Espaciado de los envíos de fondo de D-008.
    pub const BACKGROUND_SPACING: Duration = Duration::from_secs(15);
    /// Primer escalón del backoff ante rate limit.
    pub const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(60);
    /// Tope del backoff ante rate limit.
    pub const RATE_LIMIT_BACKOFF_MAX: Duration = Duration::from_secs(600);

    /// Ventana y envíos máximos: la ventana solo puede crecer y el máximo solo bajar
    /// (mínimo 1).
    #[must_use]
    pub fn with_window(mut self, window: Duration, max_per_window: usize) -> Self {
        self.window = self.window.max(window.min(MAX_DURATION));
        self.max_per_window = max_per_window.clamp(1, self.max_per_window);
        self
    }

    /// Espaciado mínimo entre envíos (solo puede crecer).
    #[must_use]
    pub fn with_min_spacing(mut self, spacing: Duration) -> Self {
        self.min_spacing = self.min_spacing.max(spacing.min(MAX_DURATION));
        self.background_spacing = self.background_spacing.max(self.min_spacing);
        self
    }

    /// Espaciado de los envíos de fondo (solo puede crecer).
    #[must_use]
    pub fn with_background_spacing(mut self, spacing: Duration) -> Self {
        self.background_spacing = self.background_spacing.max(spacing.min(MAX_DURATION));
        self
    }

    /// Ventana deslizante.
    pub const fn window(&self) -> Duration {
        self.window
    }

    /// Envíos máximos por ventana.
    pub const fn max_per_window(&self) -> usize {
        self.max_per_window
    }

    /// Espaciado mínimo entre envíos.
    pub const fn min_spacing(&self) -> Duration {
        self.min_spacing
    }

    /// Espaciado de los envíos de fondo.
    pub const fn background_spacing(&self) -> Duration {
        self.background_spacing
    }
}

impl Default for LimiterConfig {
    fn default() -> Self {
        Self {
            window: Self::WINDOW,
            max_per_window: Self::MAX_PER_WINDOW,
            min_spacing: Self::MIN_SPACING,
            background_spacing: Self::BACKGROUND_SPACING,
            rate_limit_backoff: Self::RATE_LIMIT_BACKOFF,
            rate_limit_backoff_max: Self::RATE_LIMIT_BACKOFF_MAX,
        }
    }
}

/// Ventana deslizante: como máximo `max` eventos en cualquier intervalo de `window`.
#[derive(Debug, Clone)]
pub struct SlidingWindow {
    window: Duration,
    max: usize,
    events: VecDeque<Instant>,
}

impl SlidingWindow {
    /// Crea la ventana (`max` mínimo 1, `window` como mucho [`MAX_DURATION`]).
    pub fn new(window: Duration, max: usize) -> Self {
        let max = max.max(1);
        Self {
            window: window.min(MAX_DURATION),
            max,
            events: VecDeque::with_capacity(max),
        }
    }

    /// Primer instante (≥ `now`) en que cabe otro evento.
    pub fn next_allowed(&self, now: Instant) -> Instant {
        match self.events.front() {
            Some(&oldest) if self.events.len() >= self.max => now.max(later(oldest, self.window)),
            _ => now,
        }
    }

    /// Registra un evento.
    pub fn record(&mut self, at: Instant) {
        self.events.push_back(at);
        while self.events.len() > self.max {
            self.events.pop_front();
        }
    }

    /// Último evento registrado.
    pub fn last(&self) -> Option<Instant> {
        self.events.back().copied()
    }
}

/// Estado del limitador de `SET_ACTIVITY`.
#[derive(Debug, Clone)]
pub struct Limiter {
    config: LimiterConfig,
    sends: SlidingWindow,
    blocked_until: Option<Instant>,
    backoff_level: u32,
}

impl Limiter {
    /// Crea el limitador.
    pub fn new(config: LimiterConfig) -> Self {
        Self {
            sends: SlidingWindow::new(config.window, config.max_per_window),
            config,
            blocked_until: None,
            backoff_level: 0,
        }
    }

    /// Configuración en uso.
    pub fn config(&self) -> &LimiterConfig {
        &self.config
    }

    /// Primer instante (≥ `now`) en que se permite un envío con esa prioridad.
    pub fn next_allowed(&self, priority: Priority, now: Instant) -> Instant {
        let mut at = self.sends.next_allowed(now);
        if let Some(last) = self.sends.last() {
            at = at.max(later(last, self.config.min_spacing));
            if priority == Priority::Background {
                at = at.max(later(last, self.config.background_spacing));
            }
        }
        if let Some(until) = self.blocked_until {
            at = at.max(until);
        }
        at
    }

    /// Si hay turno, lo consume y registra el envío; si no, devuelve cuándo lo habrá.
    pub fn try_acquire(&mut self, priority: Priority, now: Instant) -> Result<(), Instant> {
        let at = self.next_allowed(priority, now);
        if at > now {
            return Err(at);
        }
        self.sends.record(now);
        Ok(())
    }

    /// Discord indicó un rate limit: bloquea los envíos con backoff exponencial y
    /// devuelve hasta cuándo.
    pub fn rate_limited(&mut self, now: Instant) -> Instant {
        let factor = 1_u32.checked_shl(self.backoff_level).unwrap_or(u32::MAX);
        let delay = self
            .config
            .rate_limit_backoff
            .saturating_mul(factor)
            .min(self.config.rate_limit_backoff_max);
        self.backoff_level = self.backoff_level.saturating_add(1).min(16);
        let until = later(now, delay);
        let until = self.blocked_until.map_or(until, |b| b.max(until));
        self.blocked_until = Some(until);
        until
    }

    /// Un envío fue aceptado: el siguiente rate limit vuelve a empezar en 60 s.
    pub fn accepted(&mut self) {
        self.backoff_level = 0;
    }

    /// Hasta cuándo dura el bloqueo por rate limit, si sigue vigente en `now`.
    pub fn blocked_until(&self, now: Instant) -> Option<Instant> {
        self.blocked_until.filter(|&until| until > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const S: Duration = Duration::from_secs(1);

    fn limiter() -> (Limiter, Instant) {
        (Limiter::new(LimiterConfig::default()), Instant::now())
    }

    #[test]
    fn defaults_are_the_ones_in_d008() {
        let c = LimiterConfig::default();
        assert_eq!(c.window(), 20 * S);
        assert_eq!(c.max_per_window(), 3);
        assert_eq!(c.min_spacing(), 5 * S);
        assert_eq!(c.background_spacing(), 15 * S);
    }

    #[test]
    fn configuration_can_only_get_stricter() {
        let relaxed = LimiterConfig::default()
            .with_window(S, 50)
            .with_min_spacing(Duration::ZERO)
            .with_background_spacing(Duration::ZERO);
        assert_eq!(relaxed, LimiterConfig::default());

        let strict = LimiterConfig::default()
            .with_window(60 * S, 2)
            .with_min_spacing(15 * S)
            .with_background_spacing(30 * S);
        assert_eq!(strict.window(), 60 * S);
        assert_eq!(strict.max_per_window(), 2);
        assert_eq!(strict.min_spacing(), 15 * S);
        assert_eq!(strict.background_spacing(), 30 * S);
        assert_eq!(
            LimiterConfig::default().with_window(S, 0).max_per_window(),
            1
        );
        // El espaciado de fondo nunca queda por debajo del general.
        let c = LimiterConfig::default().with_min_spacing(40 * S);
        assert_eq!(c.background_spacing(), 40 * S);
        // Las duraciones absurdas se acotan.
        let c = LimiterConfig::default().with_min_spacing(Duration::MAX);
        assert_eq!(c.min_spacing(), MAX_DURATION);
    }

    #[test]
    fn first_send_is_immediate_then_spacing_and_window_apply() {
        let (mut l, t0) = limiter();
        assert_eq!(l.try_acquire(Priority::Interactive, t0), Ok(()));
        assert_eq!(
            l.try_acquire(Priority::Interactive, t0 + S),
            Err(t0 + 5 * S)
        );
        assert_eq!(l.try_acquire(Priority::Interactive, t0 + 5 * S), Ok(()));
        assert_eq!(l.try_acquire(Priority::Interactive, t0 + 10 * S), Ok(()));
        // Cuarto envío: la ventana de 20 s desde el primero manda.
        assert_eq!(
            l.next_allowed(Priority::Interactive, t0 + 15 * S),
            t0 + 20 * S
        );
        assert_eq!(l.try_acquire(Priority::Interactive, t0 + 20 * S), Ok(()));
    }

    #[test]
    fn background_waits_fifteen_seconds_after_any_send() {
        let (mut l, t0) = limiter();
        assert_eq!(l.try_acquire(Priority::Background, t0), Ok(()));
        assert_eq!(l.next_allowed(Priority::Background, t0), t0 + 15 * S);
        assert_eq!(l.next_allowed(Priority::Interactive, t0), t0 + 5 * S);
        assert_eq!(l.try_acquire(Priority::Interactive, t0 + 5 * S), Ok(()));
        assert_eq!(
            l.next_allowed(Priority::Background, t0 + 6 * S),
            t0 + 20 * S
        );
    }

    #[test]
    fn rate_limit_backoff_doubles_up_to_ten_minutes_and_resets_on_success() {
        let (mut l, t0) = limiter();
        let minutes: Vec<u64> = (0..6)
            .map(|_| (l.rate_limited(t0) - t0).as_secs())
            .collect();
        // El bloqueo nunca retrocede: el segundo y siguientes parten de `t0` también.
        assert_eq!(minutes, [60, 120, 240, 480, 600, 600]);
        assert_eq!(l.blocked_until(t0), Some(t0 + 600 * S));
        assert_eq!(l.next_allowed(Priority::Interactive, t0), t0 + 600 * S);
        assert_eq!(l.blocked_until(t0 + 600 * S), None);
        l.accepted();
        let t1 = t0 + 700 * S;
        assert_eq!(l.rate_limited(t1), t1 + 60 * S);
    }

    #[test]
    fn sliding_window_counts_events() {
        let t0 = Instant::now();
        let mut w = SlidingWindow::new(60 * S, 2);
        assert_eq!(w.last(), None);
        w.record(t0);
        assert_eq!(w.next_allowed(t0), t0);
        w.record(t0 + 10 * S);
        assert_eq!(w.next_allowed(t0 + 11 * S), t0 + 60 * S);
        assert_eq!(w.last(), Some(t0 + 10 * S));
        assert_eq!(SlidingWindow::new(S, 0).next_allowed(t0), t0);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        /// Peticiones arbitrarias (instante y prioridad): los envíos concedidos nunca
        /// superan N en ninguna ventana W, respetan el espaciado, los de fondo esperan
        /// 15 s y nadie pasa durante un bloqueo por rate limit.
        #[test]
        fn grants_never_exceed_the_limits(
            requests in prop::collection::vec((0u64..120_000, any::<bool>(), prop::bool::weighted(0.05)), 1..200),
        ) {
            let config = LimiterConfig::default();
            let mut l = Limiter::new(config);
            let t0 = Instant::now();
            let mut offsets: Vec<_> = requests;
            offsets.sort_by_key(|r| r.0);
            let mut granted: Vec<(Instant, Priority)> = Vec::new();
            let mut blocks: Vec<(Instant, Instant)> = Vec::new();
            for (ms, interactive, rate_limit) in offsets {
                let now = t0 + Duration::from_millis(ms);
                if rate_limit {
                    blocks.push((now, l.rate_limited(now)));
                    continue;
                }
                let priority = if interactive { Priority::Interactive } else { Priority::Background };
                match l.try_acquire(priority, now) {
                    Ok(()) => {
                        // Solo cuentan los bloqueos ya recibidos (un envío en el mismo
                        // milisegundo pero anterior al rate limit es legítimo).
                        prop_assert!(!blocks.iter().any(|(from, until)| now >= *from && now < *until));
                        granted.push((now, priority));
                    }
                    Err(at) => prop_assert!(at > now),
                }
            }
            let n = config.max_per_window();
            for i in n..granted.len() {
                prop_assert!(granted[i].0 - granted[i - n].0 >= config.window());
            }
            for pair in granted.windows(2) {
                let gap = pair[1].0 - pair[0].0;
                prop_assert!(gap >= config.min_spacing());
                if pair[1].1 == Priority::Background {
                    prop_assert!(gap >= config.background_spacing());
                }
            }
        }

        /// Si se pide justo en `next_allowed`, se concede siempre.
        #[test]
        fn next_allowed_is_always_granted(
            steps in prop::collection::vec((0u64..30_000, any::<bool>()), 1..60),
        ) {
            let mut l = Limiter::new(LimiterConfig::default());
            let mut now = Instant::now();
            for (wait_ms, interactive) in steps {
                now += Duration::from_millis(wait_ms);
                let priority = if interactive { Priority::Interactive } else { Priority::Background };
                let at = l.next_allowed(priority, now);
                prop_assert!(at >= now);
                prop_assert_eq!(l.try_acquire(priority, at), Ok(()));
                now = at;
            }
        }
    }
}
