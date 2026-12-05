//! Plantillas de texto con variables (`docs/ARCHITECTURE.md` §5.3).
//!
//! Variables: `{time}` (HH:MM local), `{date}`, `{uptime}` (desde la activación),
//! `{random:a|b|c}`, `{counter}` (veces que se activó el preset) y `{preset}` (título).
//! `{{` y `}}` producen llaves literales. Una variable desconocida o una llave sin cerrar
//! se dejan tal cual y se informan como incidencia.
//!
//! El resultado incluye `refresh_at`: el primer instante en que el texto cambiaría
//! (siguiente minuto para `{time}` y `{uptime}`, medianoche local para `{date}`). El
//! motor reenvía la actividad entonces, con prioridad de fondo.

use std::fmt::Write as _;

use serde::Serialize;

use crate::discord::backoff::SplitMix64;
use crate::time::{DAY_MS, LocalInstant, MINUTE_MS};

/// Idioma de los formatos (`{date}`, `{uptime}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// Español: `05/12/2026`, `1 h 05 min`.
    #[default]
    Es,
    /// Inglés: `12/05/2026`, `1h 05m`.
    En,
}

/// Datos con los que se rellenan las variables.
#[derive(Debug, Clone, Copy)]
pub struct TemplateContext<'a> {
    /// Ahora, en hora local.
    pub now: LocalInstant,
    /// Cuándo se activó el preset (ms UTC).
    pub activated_ms: i64,
    /// Título del preset.
    pub preset: &'a str,
    /// Veces que se ha activado el preset.
    pub counter: u64,
    /// Semilla de `{random}`: fija durante una activación para que el texto no cambie en
    /// cada refresco.
    pub seed: u64,
    /// Idioma de los formatos.
    pub lang: Lang,
}

/// Incidencia de una plantilla (el texto se renderiza igualmente).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TemplateIssue {
    /// Variable que no existe (se deja tal cual).
    UnknownVariable {
        /// Nombre tal como se escribió.
        name: String,
    },
    /// `{` sin `}` (se deja tal cual).
    Unclosed,
    /// `{random:}` sin opciones.
    EmptyChoice,
}

/// Texto renderizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// Resultado.
    pub text: String,
    /// Siguiente instante (ms UTC) en que el resultado cambiaría, si depende del tiempo.
    pub refresh_at: Option<i64>,
    /// Incidencias.
    pub issues: Vec<TemplateIssue>,
}

/// Nombres de las variables admitidas (para la ayuda de la UI).
pub const VARIABLES: &[&str] = &["time", "date", "uptime", "random:a|b", "counter", "preset"];

fn earliest(a: Option<i64>, b: i64) -> i64 {
    a.map_or(b, |a| a.min(b))
}

fn next_minute(utc_ms: i64) -> i64 {
    (utc_ms.div_euclid(MINUTE_MS) + 1) * MINUTE_MS
}

/// Formatea una duración en minutos según el idioma.
pub fn format_duration(ms: i64, lang: Lang) -> String {
    let minutes = ms.max(0) / MINUTE_MS;
    let (h, m) = (minutes / 60, minutes % 60);
    match (lang, h) {
        (Lang::Es, 0) => format!("{m} min"),
        (Lang::Es, _) => format!("{h} h {m:02} min"),
        (Lang::En, 0) => format!("{m}m"),
        (Lang::En, _) => format!("{h}h {m:02}m"),
    }
}

/// Renderiza una plantilla.
pub fn render(template: &str, ctx: &TemplateContext<'_>) -> Rendered {
    let mut out = String::with_capacity(template.len());
    let mut refresh_at = None;
    let mut issues = Vec::new();
    let mut randoms = 0u64;
    let mut rest = template;

    while let Some(pos) = rest.find(['{', '}']) {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if let Some(after) = tail.strip_prefix("{{") {
            out.push('{');
            rest = after;
            continue;
        }
        if let Some(after) = tail.strip_prefix("}}") {
            out.push('}');
            rest = after;
            continue;
        }
        if let Some(after) = tail.strip_prefix('}') {
            out.push('}');
            rest = after;
            continue;
        }
        // `{` que abre una variable.
        let Some(end) = tail.find('}') else {
            issues.push(TemplateIssue::Unclosed);
            out.push_str(tail);
            rest = "";
            break;
        };
        let inner = &tail[1..end];
        rest = &tail[end + 1..];
        let (name, arg) = match inner.split_once(':') {
            Some((name, arg)) => (name.trim(), Some(arg)),
            None => (inner.trim(), None),
        };
        match (name, arg) {
            ("time", None) => {
                let c = ctx.now.civil();
                let _ = write!(out, "{:02}:{:02}", c.hour, c.minute);
                refresh_at = Some(earliest(refresh_at, next_minute(ctx.now.utc_ms)));
            }
            ("date", None) => {
                let c = ctx.now.civil();
                let (first, second) = match ctx.lang {
                    Lang::Es => (c.day, c.month),
                    Lang::En => (c.month, c.day),
                };
                let _ = write!(out, "{first:02}/{second:02}/{:04}", c.year);
                refresh_at = Some(earliest(refresh_at, ctx.now.local_midnight_utc() + DAY_MS));
            }
            ("uptime", None) => {
                let elapsed = (ctx.now.utc_ms - ctx.activated_ms).max(0);
                out.push_str(&format_duration(elapsed, ctx.lang));
                let next = ctx.activated_ms + (elapsed / MINUTE_MS + 1) * MINUTE_MS;
                refresh_at = Some(earliest(refresh_at, next));
            }
            ("counter", None) => out.push_str(&ctx.counter.to_string()),
            ("preset", None) => out.push_str(ctx.preset),
            ("random", Some(arg)) => {
                let options: Vec<&str> = arg.split('|').filter(|o| !o.is_empty()).collect();
                if options.is_empty() {
                    issues.push(TemplateIssue::EmptyChoice);
                } else {
                    let mut rng = SplitMix64::new(ctx.seed ^ randoms.wrapping_mul(0x9E37_79B9));
                    let len = u64::try_from(options.len()).unwrap_or(1);
                    let index = usize::try_from(rng.next_u64() % len).unwrap_or(0);
                    out.push_str(options[index]);
                }
                randoms += 1;
            }
            _ => {
                issues.push(TemplateIssue::UnknownVariable {
                    name: inner.chars().take(32).collect(),
                });
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
    }
    out.push_str(rest);
    Rendered {
        text: out,
        refresh_at,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::FixedOffset;
    use proptest::prelude::*;

    // 2026-12-05 14:37:12 UTC (sábado).
    const NOW: i64 = 1_796_481_432_000;

    fn ctx(offset: i32) -> TemplateContext<'static> {
        TemplateContext {
            now: LocalInstant::new(NOW, &FixedOffset(offset)),
            activated_ms: NOW - 65 * MINUTE_MS - 30_000,
            preset: "Claude Code",
            counter: 7,
            seed: 42,
            lang: Lang::Es,
        }
    }

    #[test]
    fn plain_text_is_unchanged() {
        let r = render("Programando con IA 🎮", &ctx(0));
        assert_eq!(r.text, "Programando con IA 🎮");
        assert_eq!(r.refresh_at, None);
        assert_eq!(r.issues, Vec::new());
    }

    #[test]
    fn time_and_date_follow_the_local_offset() {
        let r = render("{time} · {date}", &ctx(60));
        assert_eq!(r.text, "15:37 · 05/12/2026");
        // Próximo minuto (antes que la medianoche).
        assert_eq!(r.refresh_at, Some(next_minute(NOW)));
        let late = render("{date}", &ctx(10 * 60));
        assert_eq!(late.text, "06/12/2026");
        let en = render(
            "{date}",
            &TemplateContext {
                lang: Lang::En,
                ..ctx(0)
            },
        );
        assert_eq!(en.text, "12/05/2026");
        // Solo fecha: se refresca a la medianoche local.
        let midnight = LocalInstant::new(NOW, &FixedOffset(60)).local_midnight_utc() + DAY_MS;
        assert_eq!(render("{date}", &ctx(60)).refresh_at, Some(midnight));
    }

    #[test]
    fn uptime_counter_and_preset() {
        let r = render("{preset} #{counter} · {uptime}", &ctx(0));
        assert_eq!(r.text, "Claude Code #7 · 1 h 05 min");
        // Cambia cuando se cumplan 66 minutos desde la activación.
        assert_eq!(r.refresh_at, Some(ctx(0).activated_ms + 66 * MINUTE_MS));
        assert_eq!(format_duration(5 * MINUTE_MS, Lang::Es), "5 min");
        assert_eq!(format_duration(-1, Lang::En), "0m");
        assert_eq!(format_duration(125 * MINUTE_MS, Lang::En), "2h 05m");
    }

    #[test]
    fn random_is_stable_per_seed_and_per_position() {
        let a = render("{random:uno|dos|tres} {random:uno|dos|tres}", &ctx(0));
        let b = render("{random:uno|dos|tres} {random:uno|dos|tres}", &ctx(0));
        assert_eq!(a, b);
        let words: Vec<&str> = a.text.split(' ').collect();
        assert!(words.iter().all(|w| ["uno", "dos", "tres"].contains(w)));
        // Con muchas semillas salen todas las opciones.
        let mut seen = std::collections::HashSet::new();
        for seed in 0..200 {
            let c = TemplateContext { seed, ..ctx(0) };
            seen.insert(render("{random:a|b|c}", &c).text);
        }
        assert_eq!(seen.len(), 3);
        let empty = render("x{random:||}y", &ctx(0));
        assert_eq!(empty.text, "xy");
        assert_eq!(empty.issues, vec![TemplateIssue::EmptyChoice]);
    }

    #[test]
    fn escapes_unknown_and_unclosed() {
        let r = render("{{literal}} y {nada} y }", &ctx(0));
        assert_eq!(r.text, "{literal} y {nada} y }");
        assert_eq!(
            r.issues,
            vec![TemplateIssue::UnknownVariable {
                name: "nada".into()
            }]
        );
        let r = render("abre {time", &ctx(0));
        assert_eq!(r.text, "abre {time");
        assert_eq!(r.issues, vec![TemplateIssue::Unclosed]);
        // `{time:x}` no es una variable válida.
        assert_eq!(render("{time:x}", &ctx(0)).text, "{time:x}");
        assert_eq!(render("{ time }", &ctx(0)).text, "14:37");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn never_panics_and_text_without_braces_is_identity(s in "\\PC{0,64}") {
            let r = render(&s, &ctx(0));
            if !s.contains(['{', '}']) {
                prop_assert_eq!(r.text, s);
            }
        }

        #[test]
        fn escaped_braces_round_trip(s in "[a-z {}]{0,32}") {
            let escaped = s.replace('{', "{{").replace('}', "}}");
            prop_assert_eq!(render(&escaped, &ctx(0)).text, s);
        }
    }
}
