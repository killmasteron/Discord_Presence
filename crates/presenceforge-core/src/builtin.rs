//! Presets por defecto, embebidos en el binario.
//!
//! Cada uno tiene una **clave estable** y una **revisión**. Si una versión futura cambia
//! su contenido, sube la revisión: los presets que el usuario no modificó se actualizan
//! solos y los modificados conservan sus cambios (`library`).
//!
//! No incluyen logos de terceros (§3.4 de la especificación): solo textos. El usuario
//! puede añadir una imagen propia (asset de su aplicación o URL).

use crate::discord::ActivityType;
use crate::preset::{ActivityTemplate, ButtonTemplate, Field, TimeMode};

/// Definición de un preset por defecto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinPreset {
    /// Clave estable.
    pub key: &'static str,
    /// Revisión del contenido.
    pub rev: u32,
    /// Título en la biblioteca.
    pub title: &'static str,
    /// Etiquetas.
    pub tags: &'static [&'static str],
    /// Plantilla.
    pub activity: ActivityTemplate,
}

impl BuiltinPreset {
    /// Etiquetas como `String`.
    pub fn tags(&self) -> Vec<String> {
        self.tags.iter().map(|t| (*t).to_owned()).collect()
    }

    /// Huella del contenido embebido.
    pub fn fingerprint(&self) -> String {
        crate::preset::fingerprint(self.title, &self.tags(), &self.activity)
    }
}

fn template(
    kind: ActivityType,
    name: &str,
    details: &str,
    state: &str,
    time: TimeMode,
) -> ActivityTemplate {
    ActivityTemplate {
        kind,
        name: Field::on(name.to_owned()),
        details: Field::on(details.to_owned()),
        state: Field::on(state.to_owned()),
        time,
        ..ActivityTemplate::default()
    }
}

fn preset(
    key: &'static str,
    title: &'static str,
    tags: &'static [&'static str],
    activity: ActivityTemplate,
) -> BuiltinPreset {
    BuiltinPreset {
        key,
        rev: 1,
        title,
        tags,
        activity,
    }
}

/// Todos los presets por defecto, en el orden en que aparecen la primera vez.
#[allow(clippy::too_many_lines)] // tabla de datos: dividirla no la haría más clara
pub fn builtins() -> Vec<BuiltinPreset> {
    use ActivityType::{Listening, Playing, Watching};
    use TimeMode::{None, SinceActivation};

    let mut claude = template(
        Playing,
        "Claude Code",
        "Programando con IA",
        "Construyendo algo grande",
        SinceActivation,
    );
    // Botón opcional: desactivado hasta que el usuario lo quiera.
    claude.buttons = vec![ButtonTemplate {
        enabled: false,
        label: "Ver Claude Code".into(),
        url: "https://claude.com/claude-code".into(),
    }];

    vec![
        preset(
            "claude-code",
            "Claude Code",
            &["programación", "IA"],
            claude,
        ),
        preset(
            "gta-vi",
            "GTA VI",
            &["juegos"],
            template(
                Playing,
                "GTA VI",
                "Explorando Leonida",
                "Vice City",
                SinceActivation,
            ),
        ),
        preset(
            "x",
            "X (Twitter)",
            &["redes"],
            template(Watching, "X", "Scrolleando el timeline", "En X", None),
        ),
        preset(
            "vs-code",
            "Programando en VS Code",
            &["programación"],
            template(
                Playing,
                "Visual Studio Code",
                "Programando en VS Code",
                "Editando código",
                SinceActivation,
            ),
        ),
        preset(
            "musica",
            "Escuchando música",
            &["música"],
            template(
                Listening,
                "Música",
                "Escuchando música",
                "Mi lista de reproducción",
                SinceActivation,
            ),
        ),
        preset(
            "estudiando",
            "Estudiando",
            &["estudio"],
            template(
                Playing,
                "Estudiando",
                "Estudiando",
                "Concentración total",
                SinceActivation,
            ),
        ),
        preset(
            "reunion",
            "En una reunión",
            &["trabajo"],
            template(
                Playing,
                "Reunión",
                "En una reunión",
                "No molestar",
                SinceActivation,
            ),
        ),
        preset(
            "afk",
            "AFK / Vuelvo enseguida",
            &["estado"],
            template(Playing, "AFK", "AFK", "Vuelvo enseguida", None),
        ),
        preset(
            "streameando",
            "Streameando",
            &["directo"],
            // «Streaming» (tipo 1) no se admite por RPC: se usa «Jugando».
            template(
                Playing,
                "En directo",
                "Streameando",
                "Pásate a saludar",
                SinceActivation,
            ),
        ),
        preset(
            "serie",
            "Viendo una serie",
            &["ocio"],
            template(
                Watching,
                "Serie",
                "Viendo una serie",
                "Episodio nuevo",
                None,
            ),
        ),
    ]
}

/// Busca un preset por defecto por su clave.
pub fn find(key: &str) -> Option<BuiltinPreset> {
    builtins().into_iter().find(|b| b.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_contents_valid() {
        let all = builtins();
        assert_eq!(all.len(), 10);
        let mut keys: Vec<_> = all.iter().map(|b| b.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), all.len());
        for b in &all {
            assert!(b.activity.check().is_ok(), "{}", b.key);
            assert!(b.rev >= 1);
            assert_eq!(find(b.key).as_ref(), Some(b));
        }
        assert_eq!(find("no-existe"), None);
    }

    #[test]
    fn the_three_named_in_the_spec_are_first() {
        let keys: Vec<_> = builtins().iter().map(|b| b.key).collect();
        assert_eq!(&keys[..3], ["claude-code", "gta-vi", "x"]);
        let claude = find("claude-code").unwrap();
        assert_eq!(claude.activity.details.value, "Programando con IA");
        assert_eq!(claude.activity.time, TimeMode::SinceActivation);
        assert!(!claude.activity.buttons[0].enabled);
        let x = find("x").unwrap();
        assert_eq!(x.activity.kind, ActivityType::Watching);
    }
}
