//! Presets por defecto, embebidos en el binario.
//!
//! Cada uno tiene una **clave estable** y una **revisión**. Si una versión futura cambia
//! su contenido, sube la revisión: los presets que el usuario no modificó se actualizan
//! solos y los modificados conservan sus cambios (`library`).
//!
//! No incluyen logos de terceros (§3.4 de la especificación). Sus imágenes son iconos
//! propios del proyecto (`tools/assets/preset-icons.mjs`), publicados en el repositorio y
//! enlazados por URL https: los descarga Discord, no la app, y el exe no los lleva dentro.
//! El usuario puede cambiarlos por un asset de su aplicación o por otra URL.

use crate::discord::ActivityType;
use crate::preset::{ActivityTemplate, ButtonTemplate, Field, ImageTemplate, TimeMode};

/// Carpeta pública de las imágenes de los presets incluidos. Si cambia un dibujo, va a
/// una carpeta nueva (`v2/`): Discord guarda las imágenes en caché por URL.
pub const IMAGE_BASE: &str =
    "https://raw.githubusercontent.com/alexdevsys/Discord_Presence/main/assets/presets/v1";

/// Revisión actual del contenido de los presets incluidos (2: imágenes y «Reproduciendo»;
/// 3: las imágenes se sirven desde la nueva dirección del repositorio).
const REV: u32 = 3;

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

/// Preset incluido con su imagen grande (`<IMAGE_BASE>/<clave>.png`).
fn preset(
    key: &'static str,
    title: &'static str,
    tags: &'static [&'static str],
    mut activity: ActivityTemplate,
    image_text: &str,
) -> BuiltinPreset {
    activity.large_image = Field::on(ImageTemplate {
        image: format!("{IMAGE_BASE}/{key}.png"),
        text: Field::on(image_text.to_owned()),
        url: Field::off(),
    });
    BuiltinPreset {
        key,
        rev: REV,
        title,
        tags,
        activity,
    }
}

/// «Reproduciendo» en bucle: barra de progreso con Escuchando o Viendo.
const fn playing_for(seconds: u32) -> TimeMode {
    TimeMode::Progress {
        seconds,
        position_secs: 0,
        repeat: true,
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
            "Programando con IA",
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
            "Rumbo a Vice City",
        ),
        preset(
            "x",
            "X (Twitter)",
            &["redes"],
            template(Watching, "X", "Scrolleando el timeline", "En X", None),
            "Leyendo el timeline",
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
            "Escribiendo código",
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
                playing_for(210),
            ),
            "Sonando ahora",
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
            "Modo estudio",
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
            "En llamada",
        ),
        preset(
            "afk",
            "AFK / Vuelvo enseguida",
            &["estado"],
            template(Playing, "AFK", "AFK", "Vuelvo enseguida", None),
            "Ahora vuelvo",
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
            "En directo",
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
                playing_for(2640),
            ),
            "Un episodio más",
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
            let image = &b.activity.large_image;
            assert!(image.enabled, "{}", b.key);
            assert_eq!(image.value.image, format!("{IMAGE_BASE}/{}.png", b.key));
            assert!(image.value.image.len() <= 256);
            // El PNG existe en el repositorio (los presets lo enlazan por URL).
            let png = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/presets/v1")
                .join(format!("{}.png", b.key));
            assert!(png.is_file(), "falta {}", png.display());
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
