//! Plantilla de actividad → `Activity` lista para validar (`docs/ARCHITECTURE.md` §5.3).
//!
//! Se renderizan los textos (nombre, líneas, textos de imágenes y etiquetas de botones);
//! las URL y las claves de imagen se copian tal cual. Los campos desactivados no se
//! envían. El modo de tiempo se convierte en `timestamps` en milisegundos.

use serde::Serialize;

use crate::discord::{Activity, ActivityImage, Button, Party, PartySize, TextLine, Timestamps};
use crate::preset::{ActivityTemplate, Field, ImageTemplate, TimeMode};
use crate::template::{TemplateContext, TemplateIssue, render};
use crate::time::DAY_MS;

/// Incidencia de plantilla en un campo concreto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FieldTemplateIssue {
    /// Campo (nombre del protocolo, p. ej. `details` o `buttons[0].label`).
    pub field: String,
    /// Incidencia.
    pub issue: TemplateIssue,
}

/// Resultado de renderizar una plantilla de actividad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedActivity {
    /// Actividad (sin validar).
    pub activity: Activity,
    /// Siguiente instante (ms UTC) en que cambiaría.
    pub refresh_at: Option<i64>,
    /// Incidencias de las plantillas.
    pub template_issues: Vec<FieldTemplateIssue>,
}

struct Renderer<'a, 'b> {
    ctx: &'a TemplateContext<'b>,
    refresh_at: Option<i64>,
    issues: Vec<FieldTemplateIssue>,
}

impl Renderer<'_, '_> {
    fn text(&mut self, field: &str, template: &str) -> String {
        let r = render(template, self.ctx);
        if let Some(at) = r.refresh_at {
            self.refresh_at = Some(self.refresh_at.map_or(at, |cur| cur.min(at)));
        }
        self.issues
            .extend(r.issues.into_iter().map(|issue| FieldTemplateIssue {
                field: field.to_owned(),
                issue,
            }));
        r.text
    }

    fn line(&mut self, field: &str, text: &Field<String>, url: &Field<String>) -> Option<TextLine> {
        let value = text.get()?;
        let mut line = TextLine::new(self.text(field, value));
        line.url = url.get().cloned();
        Some(line)
    }

    fn image(&mut self, prefix: &str, image: &Field<ImageTemplate>) -> Option<ActivityImage> {
        let image = image.get()?;
        let mut out = ActivityImage::new(image.image.clone());
        if let Some(text) = image.text.get() {
            out.text = Some(self.text(&format!("assets.{prefix}_text"), text));
        }
        out.url = image.url.get().cloned();
        Some(out)
    }
}

fn ms(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// Renderiza la plantilla. `persistent_start` es el inicio guardado para
/// [`TimeMode::Persistent`] (si falta se usa la activación).
pub fn render_activity(
    template: &ActivityTemplate,
    ctx: &TemplateContext<'_>,
    persistent_start: Option<i64>,
) -> RenderedActivity {
    let mut r = Renderer {
        ctx,
        refresh_at: None,
        issues: Vec::new(),
    };
    let name = template.name.get().map(|n| r.text("name", n));
    let details = r.line("details", &template.details, &template.details_url);
    let state = r.line("state", &template.state, &template.state_url);
    let large_image = r.image("large", &template.large_image);
    let small_image = r.image("small", &template.small_image);
    let buttons = template
        .buttons
        .iter()
        .enumerate()
        .filter(|(_, b)| b.enabled)
        .map(|(i, b)| {
            Button::new(
                r.text(&format!("buttons[{i}].label"), &b.label),
                b.url.clone(),
            )
        })
        .collect();

    let activated = ctx.activated_ms;
    let timestamps = match template.time {
        TimeMode::None => None,
        TimeMode::SinceActivation => Some((Some(ms(activated)), None)),
        TimeMode::SinceDate { at_ms } => Some((Some(at_ms), None)),
        TimeMode::UntilDate { at_ms } => Some((None, Some(at_ms))),
        TimeMode::FixedDuration { seconds } => Some((
            Some(ms(activated)),
            Some(ms(activated + i64::from(seconds) * 1000)),
        )),
        TimeMode::LocalTime => {
            let midnight = ctx.now.local_midnight_utc();
            let next = midnight + DAY_MS;
            r.refresh_at = Some(r.refresh_at.map_or(next, |cur| cur.min(next)));
            Some((Some(ms(midnight)), None))
        }
        TimeMode::Persistent => Some((Some(ms(persistent_start.unwrap_or(activated))), None)),
        TimeMode::Progress {
            seconds,
            position_secs,
            repeat,
        } => {
            let len = i64::from(seconds.max(1)) * 1000;
            let mut start = activated - i64::from(position_secs.min(seconds)) * 1000;
            if repeat {
                // Vuelta en curso; al acabar, el motor vuelve a renderizar y envía la
                // siguiente (como mucho una cada `PROGRESS_MIN_SECS`).
                let now = ctx.now.utc_ms;
                if now >= start + len {
                    start += (now - start) / len * len;
                }
                let next = start + len;
                r.refresh_at = Some(r.refresh_at.map_or(next, |cur| cur.min(next)));
            }
            Some((Some(ms(start)), Some(ms(start + len))))
        }
    }
    .map(|(start, end)| Timestamps { start, end });

    let party = template.party.get().map(|p| Party {
        id: None,
        size: Some(PartySize {
            current: p.current,
            max: p.max,
        }),
    });

    RenderedActivity {
        activity: Activity {
            kind: template.kind,
            name,
            status_display_type: template.status_display.get().copied(),
            details,
            state,
            timestamps,
            large_image,
            small_image,
            party,
            buttons,
        },
        refresh_at: r.refresh_at,
        template_issues: r.issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;
    use crate::discord::{ActivityType, StatusDisplayType};
    use crate::preset::{ButtonTemplate, PartyTemplate};
    use crate::template::Lang;
    use crate::time::{FixedOffset, LocalInstant, MINUTE_MS};

    const NOW: i64 = 1_796_481_432_000;

    fn ctx() -> TemplateContext<'static> {
        TemplateContext {
            now: LocalInstant::new(NOW, &FixedOffset(60)),
            activated_ms: NOW - 10 * MINUTE_MS,
            preset: "Prueba",
            counter: 3,
            seed: 9,
            lang: Lang::Es,
        }
    }

    fn full() -> ActivityTemplate {
        ActivityTemplate {
            kind: ActivityType::Listening,
            name: Field::on("Música {counter}".into()),
            status_display: Field::on(StatusDisplayType::Details),
            details: Field::on("{time} {nada}".into()),
            details_url: Field::on("https://example.com/d".into()),
            state: Field::on("Estado".into()),
            state_url: Field::off_with("https://example.com/s".into()),
            large_image: Field::on(ImageTemplate {
                image: "logo".into(),
                text: Field::on("{preset}".into()),
                url: Field::off_with("https://example.com/i".into()),
            }),
            small_image: Field::off_with(ImageTemplate::default()),
            time: TimeMode::FixedDuration { seconds: 90 },
            party: Field::on(PartyTemplate { current: 2, max: 5 }),
            buttons: vec![
                ButtonTemplate {
                    enabled: true,
                    label: "Ver {preset}".into(),
                    url: "https://example.com/b".into(),
                },
                ButtonTemplate {
                    enabled: false,
                    label: "Oculto".into(),
                    url: "https://example.com/c".into(),
                },
            ],
        }
    }

    #[test]
    fn renders_enabled_fields_only() {
        let r = render_activity(&full(), &ctx(), None);
        let a = &r.activity;
        assert_eq!(a.kind, ActivityType::Listening);
        assert_eq!(a.name.as_deref(), Some("Música 3"));
        assert_eq!(a.status_display_type, Some(StatusDisplayType::Details));
        let details = a.details.as_ref().unwrap();
        assert_eq!(details.text, "15:37 {nada}");
        assert_eq!(details.url.as_deref(), Some("https://example.com/d"));
        assert_eq!(a.state.as_ref().unwrap().url, None);
        let large = a.large_image.as_ref().unwrap();
        assert_eq!(large.text.as_deref(), Some("Prueba"));
        assert_eq!(large.url, None);
        assert!(a.small_image.is_none());
        let ts = a.timestamps.unwrap();
        assert_eq!(ts.start, Some(ms(ctx().activated_ms)));
        assert_eq!(ts.end, Some(ms(ctx().activated_ms + 90_000)));
        assert_eq!(a.party.as_ref().unwrap().size.unwrap().max, 5);
        assert_eq!(
            a.buttons,
            vec![Button::new("Ver Prueba", "https://example.com/b")]
        );
        assert_eq!(r.refresh_at, Some((NOW / MINUTE_MS + 1) * MINUTE_MS));
        assert_eq!(
            r.template_issues,
            vec![FieldTemplateIssue {
                field: "details".into(),
                issue: TemplateIssue::UnknownVariable {
                    name: "nada".into()
                },
            }]
        );
    }

    #[test]
    fn time_modes() {
        let mut t = full();
        t.details = Field::on("Sin variables".into());
        let start = |t: &ActivityTemplate, persistent| {
            render_activity(t, &ctx(), persistent).activity.timestamps
        };
        t.time = TimeMode::None;
        assert_eq!(start(&t, None), None);
        t.time = TimeMode::SinceDate { at_ms: 5 };
        assert_eq!(start(&t, None).unwrap().start, Some(5));
        t.time = TimeMode::UntilDate { at_ms: 7 };
        assert_eq!(
            start(&t, None).unwrap(),
            Timestamps {
                start: None,
                end: Some(7)
            }
        );
        t.time = TimeMode::Persistent;
        assert_eq!(start(&t, Some(11)).unwrap().start, Some(11));
        assert_eq!(start(&t, None).unwrap().start, Some(ms(ctx().activated_ms)));
        t.time = TimeMode::LocalTime;
        let midnight = ctx().now.local_midnight_utc();
        let r = render_activity(&t, &ctx(), None);
        assert_eq!(r.activity.timestamps.unwrap().start, Some(ms(midnight)));
        assert_eq!(r.refresh_at, Some(midnight + DAY_MS));
    }

    #[test]
    fn progress_sends_start_and_end_and_loops_when_asked() {
        let mut t = full();
        t.details = Field::on("Sin variables".into());
        let second = 1000;
        let activated = ctx().activated_ms; // hace 600 s
        t.time = TimeMode::Progress {
            seconds: 240,
            position_secs: 30,
            repeat: false,
        };
        let r = render_activity(&t, &ctx(), None);
        let ts = r.activity.timestamps.unwrap();
        assert_eq!(ts.start, Some(ms(activated - 30 * second)));
        assert_eq!(ts.end, Some(ms(activated + 210 * second)));
        assert_eq!(r.refresh_at, None);

        // Con «repetir»: 630 s desde el inicio virtual → tercera vuelta (empezó en 480 s).
        t.time = TimeMode::Progress {
            seconds: 240,
            position_secs: 30,
            repeat: true,
        };
        let r = render_activity(&t, &ctx(), None);
        let ts = r.activity.timestamps.unwrap();
        let lap = activated + 450 * second;
        assert_eq!(ts.start, Some(ms(lap)));
        assert_eq!(ts.end, Some(ms(lap + 240 * second)));
        assert_eq!(r.refresh_at, Some(lap + 240 * second));
        assert!(r.activity.validate().is_valid());
    }

    #[test]
    fn every_builtin_renders_to_a_valid_activity() {
        for b in builtin::builtins() {
            let r = render_activity(&b.activity, &ctx(), None);
            assert!(r.template_issues.is_empty(), "{}", b.key);
            let v = r.activity.validate();
            assert!(v.is_valid(), "{}: {:?}", b.key, v.issues());
        }
    }
}
