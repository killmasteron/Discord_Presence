//! Backoff exponencial con *jitter* para reconectar (1 s → 30 s, §3.3 de la
//! especificación) y un generador pseudoaleatorio mínimo con semilla inyectable.

use std::time::Duration;

use super::limiter::MAX_DURATION;

/// Parámetros del backoff de reconexión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackoffConfig {
    /// Primer retardo (y mínimo de cualquier retardo).
    pub initial: Duration,
    /// Retardo máximo.
    pub max: Duration,
}

impl Default for BackoffConfig {
    fn default() -> Self {
        Self {
            initial: Duration::from_secs(1),
            max: Duration::from_secs(30),
        }
    }
}

/// Backoff exponencial: el retardo base se duplica en cada intento hasta el máximo, y se
/// le resta un *jitter* aleatorio de hasta el 20 % sin bajar nunca de `initial`. Así los
/// retardos quedan siempre en `[initial, max]`.
#[derive(Debug, Clone)]
pub struct Backoff {
    initial: Duration,
    max: Duration,
    attempt: u32,
    rng: SplitMix64,
}

impl Backoff {
    /// Crea el backoff con una semilla para el *jitter*.
    pub fn new(config: BackoffConfig, seed: u64) -> Self {
        let initial = config.initial.clamp(Duration::from_millis(1), MAX_DURATION);
        Self {
            initial,
            max: config.max.clamp(initial, MAX_DURATION),
            attempt: 0,
            rng: SplitMix64::new(seed),
        }
    }

    /// Retardo antes del siguiente intento.
    pub fn next_delay(&mut self) -> Duration {
        let factor = 1_u32.checked_shl(self.attempt).unwrap_or(u32::MAX);
        let base = self.initial.saturating_mul(factor).min(self.max);
        if base < self.max {
            self.attempt = self.attempt.saturating_add(1);
        }
        let base_ms = u64::try_from(base.as_millis()).unwrap_or(u64::MAX);
        let jitter_ms = self.rng.next_u64() % (base_ms / 5 + 1);
        Duration::from_millis(base_ms - jitter_ms).max(self.initial)
    }

    /// Vuelve al primer escalón (tras una conexión correcta).
    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

/// `SplitMix64`: generador pseudoaleatorio pequeño y determinista (no criptográfico).
/// Basta para el *jitter* y permite pruebas reproducibles.
#[derive(Debug, Clone)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    /// Crea el generador.
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Siguiente número.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn delays_grow_from_one_to_thirty_seconds() {
        let mut b = Backoff::new(BackoffConfig::default(), 7);
        let delays: Vec<Duration> = (0..8).map(|_| b.next_delay()).collect();
        let bases = [1, 2, 4, 8, 16, 30, 30, 30];
        for (delay, base) in delays.iter().zip(bases) {
            let base = Duration::from_secs(base);
            assert!(*delay <= base, "{delay:?} > {base:?}");
            assert!(
                *delay >= base.mul_f64(0.8).max(Duration::from_secs(1)),
                "{delay:?}"
            );
        }
        b.reset();
        assert!(b.next_delay() <= Duration::from_secs(1));
    }

    #[test]
    fn jitter_is_deterministic_per_seed() {
        let run = |seed| {
            let mut b = Backoff::new(BackoffConfig::default(), seed);
            (0..10).map(|_| b.next_delay()).collect::<Vec<_>>()
        };
        assert_eq!(run(1), run(1));
        assert_ne!(run(1), run(2));
    }

    #[test]
    fn splitmix_reference_values() {
        // Valores de referencia de SplitMix64 con semilla 0.
        let mut r = SplitMix64::new(0);
        assert_eq!(r.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(r.next_u64(), 0x6E78_9E6A_A1B9_65F4);
    }

    #[test]
    fn absurd_configurations_are_bounded() {
        let mut b = Backoff::new(
            BackoffConfig {
                initial: Duration::ZERO,
                max: Duration::MAX,
            },
            3,
        );
        for _ in 0..100 {
            let d = b.next_delay();
            assert!(d >= Duration::from_millis(1) && d <= MAX_DURATION);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn delays_stay_within_bounds(seed in any::<u64>(), attempts in 1usize..64) {
            let config = BackoffConfig::default();
            let mut b = Backoff::new(config, seed);
            for _ in 0..attempts {
                let d = b.next_delay();
                prop_assert!(d >= config.initial && d <= config.max);
            }
        }
    }
}
