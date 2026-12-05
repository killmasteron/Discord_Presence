//! Snapshots `insta` del **JSON exacto** que se envía por el pipe para cada preset por
//! defecto (comando `SET_ACTIVITY` completo, compacto, con `pid` y `nonce` fijos).
//!
//! Los presets salen de los predeterminados embebidos del store (`builtin::builtins`)
//! pasados por el renderizador de plantillas, igual que en la app (D-037). Cualquier
//! cambio en el orden de campos, nombres o tipos de lo que sale hacia Discord rompe un
//! snapshot y obliga a revisarlo a mano.

#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used)]

use presenceforge_core::builtin::{self, BuiltinPreset};
use presenceforge_core::discord::protocol::set_activity_payload;
use presenceforge_core::discord::{Severity, ValidatedActivity};
use presenceforge_core::engine::render::render_activity;
use presenceforge_core::preset::ActivityTemplate;
use presenceforge_core::template::{Lang, TemplateContext};
use presenceforge_core::time::{FixedOffset, LocalInstant};

/// Inicio fijo para «tiempo transcurrido» (en la app es el instante de activación).
const START_MS: i64 = 1_796_469_777_000;

/// Nombre del snapshot de cada predeterminado (estable aunque cambie la clave).
fn snapshot_name(key: &str) -> &'static str {
    match key {
        "claude-code" => "claude_code",
        "gta-vi" => "gta_vi",
        "x" => "x_twitter",
        "vs-code" => "vs_code",
        "musica" => "escuchando_musica",
        "estudiando" => "estudiando",
        "reunion" => "en_una_reunion",
        "afk" => "afk",
        "streameando" => "streameando",
        "serie" => "viendo_una_serie",
        other => panic!("predeterminado sin snapshot: {other} (añádelo aquí y revisa el JSON)"),
    }
}

fn validated(name: &str, template: &ActivityTemplate, title: &str) -> ValidatedActivity {
    let ctx = TemplateContext {
        now: LocalInstant::new(START_MS, &FixedOffset(60)),
        activated_ms: START_MS,
        preset: title,
        counter: 1,
        seed: 1,
        lang: Lang::Es,
    };
    let rendered = render_activity(template, &ctx, None);
    assert!(rendered.template_issues.is_empty(), "{name}");
    let validation = rendered.activity.validate();
    let warnings: Vec<_> = validation
        .issues()
        .iter()
        .filter(|i| i.severity() == Severity::Warning)
        .collect();
    assert!(
        warnings.is_empty(),
        "{name}: avisos inesperados {warnings:?}"
    );
    validation
        .into_result()
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Predeterminados y, además, Claude Code con su botón activado.
fn default_presets() -> Vec<(&'static str, ValidatedActivity)> {
    let mut out: Vec<_> = builtin::builtins()
        .iter()
        .map(|b: &BuiltinPreset| {
            let name = snapshot_name(b.key);
            (name, validated(name, &b.activity, b.title))
        })
        .collect();
    let claude = builtin::find("claude-code").unwrap();
    let mut with_button = claude.activity.clone();
    for button in &mut with_button.buttons {
        button.enabled = true;
    }
    out.push((
        "claude_code_con_boton",
        validated("claude_code_con_boton", &with_button, claude.title),
    ));
    out
}

#[test]
fn default_presets_send_exactly_this_json() {
    for (name, activity) in default_presets() {
        let payload = set_activity_payload(4242, "pf-1-1", Some(&activity)).unwrap();
        let json = String::from_utf8(payload).unwrap();
        insta::assert_snapshot!(format!("preset_{name}"), json);
    }
}

#[test]
fn clearing_sends_exactly_this_json() {
    let payload = set_activity_payload(4242, "pf-1-2", None).unwrap();
    insta::assert_snapshot!("clear", String::from_utf8(payload).unwrap());
}

#[test]
fn default_presets_have_unique_keys() {
    let presets = default_presets();
    let mut keys: Vec<_> = presets.iter().map(|(k, _)| *k).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), presets.len());
}
