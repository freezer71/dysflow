//! Les polices de lecture, embarquées dans le binaire : Literata, Atkinson
//! Hyperlegible et OpenDyslexic (SIL Open Font License 1.1 ; licences dans
//! `assets/fonts/`, avis dans `NOTICE`). Seuls les deux gras de Literata
//! sont tirés des fichiers variables (voir `EMBEDDED`).
//!
//! Elles s'enregistrent au démarrage dans le système de texte de GPUI
//! (`register`) : le texte s'affiche pareil sous macOS, Windows et Linux,
//! qu'elles soient installées ou non. L'interface, elle, n'est plus en
//! Atkinson Hyperlegible : elle prend la police du système
//! (`theme::UI_FONT`), comme l'app Mac.

use std::borrow::Cow;

use gpui::App;

/// Un fichier de police embarqué.
pub struct EmbeddedFont {
    pub file: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! embed {
    ($($file:literal),* $(,)?) => {
        &[$(EmbeddedFont {
            file: $file,
            bytes: include_bytes!(concat!("../assets/fonts/", $file)),
        }),*]
    };
}

/// Chaque style de chaque famille. Literata est variable (graisse et taille
/// optique dans un fichier, l'italique dans l'autre) ; le système de texte
/// de GPUI ne choisit pas une graisse sur l'axe `wght` (il prendrait le
/// romain pour le gras des titres, que le Mac dessine à la graisse 700).
/// Ses deux gras sont donc des instances de ces fichiers, l'axe `wght`
/// fixé à 700, l'axe `opsz` gardé (la taille optique suit toujours la
/// taille du texte) :
///
/// ```text
/// fonttools varLib.instancer 'Literata[opsz,wght].ttf' wght=700 \
///     --update-name-table -o Literata-Bold.ttf
/// ```
///
/// (de même pour l'italique), puis les noms remis à la famille « Literata »,
/// style « Bold » / « Bold Italic ».
pub const EMBEDDED: &[EmbeddedFont] = embed![
    "Literata[opsz,wght].ttf",
    "Literata-Italic[opsz,wght].ttf",
    "Literata-Bold.ttf",
    "Literata-BoldItalic.ttf",
    "AtkinsonHyperlegible-Regular.ttf",
    "AtkinsonHyperlegible-Bold.ttf",
    "AtkinsonHyperlegible-Italic.ttf",
    "AtkinsonHyperlegible-BoldItalic.ttf",
    "OpenDyslexic-Regular.otf",
    "OpenDyslexic-Bold.otf",
    "OpenDyslexic-Italic.otf",
    "OpenDyslexic-BoldItalic.otf",
];

/// La famille d'une police des réglages (`config::READING_FONTS`) ; une
/// valeur inconnue lit en Literata, comme l'app Mac.
pub fn family(id: &str) -> &'static str {
    match id {
        "atkinson" => "Atkinson Hyperlegible",
        "openDyslexic" => "OpenDyslexic",
        _ => "Literata",
    }
}

/// Le nom d'une police des réglages, tel que la page le montre.
pub fn label(id: &str) -> &'static str {
    match id {
        "atkinson" => "Atkinson Hyperlegible",
        "openDyslexic" => "OpenDyslexic",
        _ => "Literata",
    }
}

/// Enregistre les polices embarquées dans le système de texte de GPUI. Un
/// échec (fichier refusé par la plateforme) se note sur la sortie
/// d'erreur : GPUI retombe alors sur une police du système.
pub fn register(cx: &App) {
    let fonts = EMBEDDED.iter().map(|f| Cow::Borrowed(f.bytes)).collect();
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        eprintln!(
            "{}",
            dysflow::tr!(
                en = "dysflow: embedded fonts refused: {:#}",
                fr = "dysflow : polices embarquées refusées : {:#}",
                err
            )
        );
    }
}
