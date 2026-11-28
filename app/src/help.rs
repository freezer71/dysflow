//! L'aide des touches (`?`) : une ligne par geste, dans l'ordre de l'aide
//! de l'app Mac, et la carte qui la montre par-dessus la lecture.
//!
//! Chaque ligne porte les touches qu'elle décrit (`presses`) : l'essai
//! vérifie qu'elles mènent bien à une action de `keymap`, et que chaque
//! action du clavier a sa ligne (sauf ⌘Q sur le Mac, dont l'aide ne change
//! pas).

use gpui::{div, point, prelude::*, px, BoxShadow, FontWeight, IntoElement, SharedString};

use crate::keymap::{KeyPress, Modifier};
use crate::kit;
use crate::theme::Palette;

pub struct HelpRow {
    /// Les touches telles qu'elles s'écrivent (« ← → », « ⌘O »).
    pub keys: String,
    pub label: &'static str,
    /// Les touches décrites, pour l'essai.
    pub presses: Vec<KeyPress>,
}

fn press(key: &str) -> KeyPress {
    KeyPress {
        key: key.to_string(),
        ..KeyPress::default()
    }
}

fn shifted(key: &str) -> KeyPress {
    KeyPress {
        shift: true,
        ..press(key)
    }
}

fn with_command(key: &str, modifier: Modifier) -> KeyPress {
    KeyPress {
        platform: modifier == Modifier::Command,
        control: modifier == Modifier::Control,
        ..press(key)
    }
}

/// Les lignes de l'aide, avec la touche de commande du système.
pub fn rows(modifier: Modifier) -> Vec<HelpRow> {
    let cmd = |key: &str| match modifier {
        Modifier::Command => format!("⌘{}", key.to_uppercase()),
        Modifier::Control => format!("Ctrl+{}", key.to_uppercase()),
    };
    let c = |key: &str| with_command(key, modifier);
    let row = |keys: String, label: &'static str, presses: Vec<KeyPress>| HelpRow {
        keys,
        label,
        presses,
    };
    use dysflow::tr;
    let mut rows = vec![
        row(
            tr!("Space", "Espace").into(),
            tr!("Play / pause", "Lecture / pause"),
            vec![press("space")],
        ),
        row(
            "← →".into(),
            tr!("Previous / next sentence", "Phrase précédente / suivante"),
            vec![press("left"), press("right")],
        ),
        row(
            "↑ ↓".into(),
            tr!("Previous / next line", "Ligne précédente / suivante"),
            vec![press("up"), press("down")],
        ),
        row(
            tr!("Home", "Début").into(),
            tr!("Back to the start", "Retour au début"),
            vec![press("home")],
        ),
        row(
            "n p".into(),
            tr!("Next / previous heading", "Titre suivant / précédent"),
            vec![press("n"), press("p")],
        ),
        row(
            format!("/ {}", cmd("f")),
            tr!("Search", "Rechercher"),
            vec![press("/"), c("f")],
        ),
        row(
            "⇧N ⇧P".into(),
            tr!("Next / previous result", "Résultat suivant / précédent"),
            vec![shifted("n"), shifted("p")],
        ),
        row("t".into(), tr!("Contents", "Sommaire"), vec![press("t")]),
        row(
            "e".into(),
            tr!("Edit the text", "Modifier le texte"),
            vec![press("e")],
        ),
        row(
            "f".into(),
            tr!("Follow the reading", "Suivre la lecture"),
            vec![press("f")],
        ),
        row(
            "+ −".into(),
            tr!("Faster / slower", "Plus vite / moins vite"),
            vec![press("+"), press("-")],
        ),
        row(
            cmd("c"),
            tr!(
                "Copy the selection, or else the sentence",
                "Copier la sélection, sinon la phrase"
            ),
            vec![c("c")],
        ),
        row(
            cmd("v"),
            tr!("Read the clipboard", "Lire le presse-papiers"),
            vec![c("v")],
        ),
        row(
            cmd("o"),
            tr!("Open a file", "Ouvrir un fichier"),
            vec![c("o")],
        ),
        row(
            cmd("w"),
            tr!("Close (reading stops)", "Fermer (la lecture s'arrête)"),
            vec![c("w")],
        ),
    ];
    // Sur le Mac (⌘), l'aide reste celle d'aujourd'hui, sans la ligne
    // « Quitter » (Ruling 34) ; ⌘Q quitte quand même.
    if modifier == Modifier::Control {
        rows.push(row(
            cmd("q"),
            tr!("Quit Dysflow", "Quitter Dysflow"),
            vec![c("q")],
        ));
    }
    rows.extend([
        row(
            tr!("Esc", "Échap").into(),
            tr!(
                "Close help, search, contents or settings",
                "Fermer l'aide, la recherche, le sommaire ou les réglages"
            ),
            vec![press("escape")],
        ),
        row("?".into(), tr!("This help", "Cette aide"), vec![press("?")]),
        row(cmd(","), tr!("Settings", "Réglages"), vec![c(",")]),
    ]);
    rows
}

/// Les touches de l'éditeur du texte (`e`), à part : elles ne passent pas
/// par `keymap` (le champ et sa barre les prennent).
pub fn editor_rows(modifier: Modifier) -> Vec<(String, &'static str)> {
    use dysflow::tr;
    let cmd = |key: &str| match modifier {
        Modifier::Command => format!("⌘{key}"),
        Modifier::Control => format!("Ctrl+{key}"),
    };
    vec![
        (
            format!("{} {}", tr!("Esc", "Échap"), cmd("↩")),
            tr!("Apply the changes", "Appliquer les modifications"),
        ),
        (
            format!("Tab ⇧Tab {} {}", cmd("]"), cmd("[")),
            tr!("Indent / outdent", "Indenter / désindenter"),
        ),
        (
            "F6".into(),
            tr!(
                "To the Cancel and Done buttons (Tab between them), and back",
                "Vers les boutons Annuler et Terminé (Tab de l'un à l'autre), et retour"
            ),
        ),
    ]
}

/// Une ligne de la grille : la touche (`kit::keycap`), puis ce qu'elle
/// fait, en 13 `chrome`. Deux cellules, à poser dans la grille.
/// `wrap` : la largeur au plus de l'intitulé, qui passe alors à la ligne.
fn key_cells(keys: String, label: &'static str, wrap: Option<f32>, p: &Palette) -> [gpui::Div; 2] {
    [
        div()
            .flex()
            .items_center()
            .child(kit::keycap(p, SharedString::from(keys))),
        div()
            .flex()
            .items_center()
            .min_w(px(0.0))
            .text_size(px(13.0))
            // La ligne de SwiftUI (16 pour 13) : 20 + 7 par rangée, comme
            // le Mac, et non la hauteur de ligne de GPUI.
            .line_height(px(16.0))
            .text_color(p.chrome())
            .child(match wrap {
                Some(width) => div().max_w(px(width)).child(label),
                None => div()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(label),
            }),
    ]
}

fn grid() -> gpui::Div {
    div()
        .grid()
        .grid_cols_max_content(2)
        .gap_x(px(18.0))
        .gap_y(px(7.0))
}

/// La carte de l'aide (`PanelContent.swift:80-144`), centrée sur la
/// lecture, sans voile : un clic à côté va au texte, un clic dessus non.
/// Elle prend la largeur de son contenu, au plus celle de la place laissée
/// (16 tout autour) ; trop haute, elle défile entre son titre et son pied. Les touches de l'éditeur
/// suivent celles du lecteur, sous leur propre titre.
/// La largeur au plus d'un intitulé des touches de l'éditeur.
const EDITOR_LABEL: f32 = 220.0;

pub fn card(modifier: Modifier, p: &Palette) -> impl IntoElement {
    let keys = rows(modifier)
        .into_iter()
        .flat_map(|row| key_cells(row.keys, row.label, None, p));
    let editor = editor_rows(modifier)
        .into_iter()
        // Les intitulés de l'éditeur passent à la ligne : la carte garde la
        // largeur des touches du lecteur, celle du Mac (qui n'a pas ces
        // lignes).
        .flat_map(|(keys, label)| key_cells(keys, label, Some(EDITOR_LABEL), p));
    div()
        .id("aide")
        .debug_selector(|| "help-card".to_string())
        // Sans voile autour, mais la carte garde ses clics et sa molette :
        // rien ne va au texte caché dessous.
        .occlude()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .max_w_full()
        .max_h_full()
        .p(px(20.0))
        .rounded(px(kit::CARD_RADIUS))
        .bg(p.background())
        .border_1()
        .border_color(p.border())
        .shadow(vec![BoxShadow {
            color: p.shadow(),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(18.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .text_color(p.text())
        .child(
            div()
                .text_size(px(14.0))
                .line_height(px(17.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(dysflow::tr!("Shortcuts", "Raccourcis")),
        )
        .child(
            div()
                .id("aide-touches")
                .flex_shrink(1.0)
                .min_h(px(0.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(7.0))
                // Deux colonnes à la largeur de leur contenu, 18 × 7. Les
                // touches de l'éditeur ont leur grille à elles : leurs
                // touches longues n'élargissent pas la colonne du lecteur,
                // qui garde celle du Mac.
                .child(grid().children(keys))
                .child(
                    div()
                        .pt(px(5.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.chrome())
                        .child(dysflow::tr!("In the editor (e)", "Dans l'éditeur (e)")),
                )
                .child(grid().children(editor)),
        )
        .child(
            div()
                .text_size(px(12.0))
                .line_height(px(15.0))
                .text_color(p.chrome())
                .child(dysflow::tr!("? or Esc to close", "? ou Échap pour fermer")),
        )
}
