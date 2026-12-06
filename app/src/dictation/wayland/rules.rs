//! Les règles pures de la saisie sous Wayland : le raccourci de collage selon
//! l'app, le keymap du clavier virtuel, les pas de touches, ce qu'on remet dans
//! le presse-papiers, la fenêtre active de Hyprland. Rien ici ne touche au
//! système : tout s'essaie sur tous les systèmes.

use std::time::Duration;

/// Le délai de remise de l'ancien contenu, après l'envoi du raccourci de collage.
pub const RESTORE_DELAY: Duration = Duration::from_millis(500);

/// Les types MIME du texte, du plus précis au plus ancien.
pub const TEXT_MIMES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];

/// Offert en plus pour le texte transitoire (les historiques KDE et `cliphist`
/// l'ignorent) ; jamais pour `copy`.
pub const SECRET_HINT: (&str, &[u8]) = ("x-kde-passwordManagerHint", b"secret");

/// La taille maximale de ce qu'on garde de l'ancien contenu, tous formats confondus.
pub const SAVE_LIMIT: usize = 64 * 1024 * 1024;
/// Le temps maximal de la lecture de l'ancien contenu.
pub const SAVE_DEADLINE: Duration = Duration::from_millis(800);

/// Les types MIME qu'une lecture du texte demande, du meilleur au moins bon.
pub const READ_MIMES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
/// Le temps maximal de la lecture d'un texte (la sélection de « Lire la
/// sélection ») : un propriétaire qui ne répond pas ne retient pas la capture.
pub const READ_DEADLINE: Duration = Duration::from_millis(250);

/// Le type de `READ_MIMES` à demander parmi ceux offerts ; `None` : pas de texte.
pub fn text_mime(offered: &[String]) -> Option<&'static str> {
    READ_MIMES
        .into_iter()
        .find(|mime| offered.iter().any(|o| o == mime))
}

/// Vrai si `WAYLAND_DISPLAY` (donné ici, lu ailleurs) nomme un compositeur :
/// sans lui, rien ne tente de s'y connecter.
pub fn wants_wayland(display: Option<&str>) -> bool {
    display.is_some_and(|d| !d.is_empty())
}

/// L'ancien contenu du presse-papiers : chaque format, avec ses octets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub formats: Vec<(String, Vec<u8>)>,
}

/// Pourquoi un format n'a pas pu être lu en entier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    TooBig,
    TooSlow,
    Failed,
}

/// Ce qu'on remet après le collage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restore {
    /// Il n'y avait rien.
    Nothing,
    /// Tous les formats offerts, dans l'ordre offert.
    Formats(Saved),
    /// Lecture incomplète : ne rien remettre plutôt qu'un contenu tronqué.
    Leave,
}

/// Décide de la remise. `offered` : les types MIME offerts par le propriétaire
/// du presse-papiers, dans son ordre ; `read` : le résultat de la lecture de
/// chacun. Les formats lus en entier reviennent, dans l'ordre offert ; un
/// format trop lent, trop gros, illisible ou absent tombe seul (jamais un
/// format tronqué, Ruling 9), sauf l'indice `SECRET_HINT` offert, remis
/// toujours. Aucun format de contenu lu en entier : `Leave`.
pub fn what_to_restore(
    offered: &[String],
    read: Vec<(String, Result<Vec<u8>, ReadError>)>,
) -> Restore {
    if offered.is_empty() {
        return Restore::Nothing;
    }
    let mut read = read;
    let mut formats = Vec::with_capacity(offered.len());
    for mime in offered {
        if let Some(i) = read.iter().position(|(m, r)| m == mime && r.is_ok()) {
            if let (m, Ok(bytes)) = read.swap_remove(i) {
                formats.push((m, bytes));
            }
        } else if mime == SECRET_HINT.0 {
            // L'indice d'un gestionnaire de mots de passe revient toujours,
            // même illisible : sans lui, les historiques (Klipper, cliphist)
            // garderaient le mot de passe remis.
            formats.push((mime.clone(), SECRET_HINT.1.to_vec()));
        }
    }
    // L'indice seul n'est pas un contenu.
    if formats.iter().all(|(m, _)| m == SECRET_HINT.0) {
        Restore::Leave
    } else {
        Restore::Formats(Saved { formats })
    }
}

/// Le keymap XKB v1 du clavier virtuel : trois touches (evdev 29, 42 et 47,
/// plus 8 pour XKB). Envoyé terminé par un NUL (tâche 4).
pub fn keymap() -> &'static str {
    r#"xkb_keymap {
  xkb_keycodes "dysflow" {
    minimum = 8;
    maximum = 255;
    <LCTL> = 37;
    <LFSH> = 50;
    <AB04> = 55;
  };
  xkb_types "dysflow" { include "complete" };
  xkb_compat "dysflow" { include "complete" };
  xkb_symbols "dysflow" {
    key <LCTL> { [ Control_L ] };
    key <LFSH> { [ Shift_L ] };
    key <AB04> { [ v, V ] };
    modifier_map Control { <LCTL> };
    modifier_map Shift { <LFSH> };
  };
};
"#
}

/// Le raccourci de collage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chord {
    CtrlV,
    CtrlShiftV,
}

/// Les terminaux, qui collent par Ctrl+Maj+V (Ctrl+V leur envoie `^V`).
const TERMINALS: [&str; 21] = [
    "kitty",
    "foot",
    "footclient",
    "Alacritty",
    "org.wezfurlong.wezterm",
    "com.mitchellh.ghostty",
    "org.gnome.Console",
    "org.gnome.Terminal",
    "gnome-terminal-server",
    "org.kde.konsole",
    "konsole",
    "xterm-256color",
    "XTerm",
    "Xfce4-terminal",
    "tilix",
    "com.raggesilver.BlackBox",
    "org.gnome.Ptyxis",
    "terminator",
    "Terminator",
    "rio",
    "com.system76.CosmicTerm",
];

/// Le raccourci de collage de l'app dont la classe est donnée (sans casse).
pub fn chord_for(class: Option<&str>) -> Chord {
    match class {
        Some(c) if TERMINALS.iter().any(|t| t.eq_ignore_ascii_case(c)) => Chord::CtrlShiftV,
        _ => Chord::CtrlV,
    }
}

/// Un pas envoyé au clavier virtuel : soit les modificateurs, soit une touche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyStep {
    pub modifiers: Option<u32>,
    /// (code evdev, enfoncée).
    pub key: Option<(u32, bool)>,
}

/// Les pas du collage : modificateurs posés, `v` enfoncé, `v` relâché, modificateurs à 0.
pub fn steps(chord: Chord) -> Vec<KeyStep> {
    // Les masques de modificateurs XKB : Shift 0x1, Control 0x4. La touche `v` est evdev 47.
    const SHIFT: u32 = 0x1;
    const CONTROL: u32 = 0x4;
    const V: u32 = 47;
    let held = match chord {
        Chord::CtrlV => CONTROL,
        Chord::CtrlShiftV => CONTROL | SHIFT,
    };
    let mods = |m| KeyStep {
        modifiers: Some(m),
        key: None,
    };
    let key = |down| KeyStep {
        modifiers: None,
        key: Some((V, down)),
    };
    vec![mods(held), key(true), key(false), mods(0)]
}

/// La fenêtre qui recevra le collage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Inconnue (hors de Hyprland, réponse illisible) : Ctrl+V.
    Unknown,
    /// Une fenêtre, et sa classe si elle en a une.
    App(Option<String>),
    /// Hyprland ne montre aucune fenêtre (espace de travail vide).
    NoWindow,
}

/// La fenêtre active, dans la réponse de `j/activewindow` de Hyprland :
/// un objet sans classe ni adresse dit qu'aucune fenêtre n'a le focus.
pub fn active_window(json: &str) -> Target {
    let Ok(serde_json::Value::Object(window)) = serde_json::from_str(json) else {
        return Target::Unknown;
    };
    let field = |name: &str| {
        window
            .get(name)
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    match (field("class"), field("address")) {
        (None, None) => Target::NoWindow,
        (class, _) => Target::App(class),
    }
}

/// Faut-il remettre l'ancien contenu à l'échéance ? Oui si notre texte est
/// toujours la sélection ; ou si un gardien de presse-papiers
/// (wl-clip-persist…) l'a repris aussitôt : la sélection n'est plus à nous,
/// mais son offre porte exactement les types de notre texte transitoire,
/// indice secret compris (Ruling 10). Jamais si notre texte suivant l'a
/// remplacé (`replaced_by_us`).
pub fn should_restore(still_ours: bool, replaced_by_us: bool, offered: &[String]) -> bool {
    if still_ours {
        return true;
    }
    if replaced_by_us {
        return false;
    }
    let ours: Vec<&str> = TEXT_MIMES.iter().copied().chain([SECRET_HINT.0]).collect();
    offered.len() == ours.len()
        && ours.iter().all(|m| offered.iter().any(|o| o == m))
        && offered.iter().all(|o| ours.contains(&o.as_str()))
}

/// La classe de la fenêtre active, dans la réponse de `j/activewindow` de Hyprland.
pub fn active_class(json: &str) -> Option<String> {
    match active_window(json) {
        Target::App(class) => class,
        Target::Unknown | Target::NoWindow => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_takes_the_most_precise_text_offered() {
        let offered = |mimes: &[&str]| mimes.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        assert_eq!(
            text_mime(&offered(&[
                "text/plain",
                "UTF8_STRING",
                "text/plain;charset=utf-8"
            ])),
            Some("text/plain;charset=utf-8")
        );
        assert_eq!(
            text_mime(&offered(&["STRING", "text/plain", "UTF8_STRING"])),
            Some("UTF8_STRING")
        );
        assert_eq!(
            text_mime(&offered(&["image/png", "text/plain"])),
            Some("text/plain")
        );
        assert_eq!(text_mime(&offered(&["image/png", "STRING"])), None);
        assert_eq!(READ_DEADLINE, Duration::from_millis(250));
    }

    fn s(x: &str) -> String {
        x.to_string()
    }

    #[test]
    fn a_terminal_gets_ctrl_shift_v() {
        assert_eq!(chord_for(Some("kitty")), Chord::CtrlShiftV);
        assert_eq!(chord_for(Some("ALACRITTY")), Chord::CtrlShiftV);
        for c in [
            "org.gnome.Ptyxis",
            "terminator",
            "Terminator",
            "rio",
            "com.system76.CosmicTerm",
        ] {
            assert_eq!(chord_for(Some(c)), Chord::CtrlShiftV, "{c}");
        }
        for c in TERMINALS {
            assert_eq!(chord_for(Some(c)), Chord::CtrlShiftV, "{c}");
        }
    }

    #[test]
    fn any_other_app_or_none_gets_ctrl_v() {
        assert_eq!(chord_for(Some("firefox")), Chord::CtrlV);
        assert_eq!(chord_for(None), Chord::CtrlV);
    }

    fn mods(m: u32) -> KeyStep {
        KeyStep {
            modifiers: Some(m),
            key: None,
        }
    }
    fn key(k: u32, down: bool) -> KeyStep {
        KeyStep {
            modifiers: None,
            key: Some((k, down)),
        }
    }

    #[test]
    fn ctrl_v_steps_set_ctrl_press_release_and_clear() {
        assert_eq!(
            steps(Chord::CtrlV),
            vec![mods(0x4), key(47, true), key(47, false), mods(0)]
        );
    }

    #[test]
    fn ctrl_shift_v_steps_add_shift() {
        assert_eq!(
            steps(Chord::CtrlShiftV),
            vec![mods(0x5), key(47, true), key(47, false), mods(0)]
        );
    }

    #[test]
    fn the_keymap_names_the_three_keys() {
        let k = keymap();
        assert!(k.starts_with("xkb_keymap {"));
        assert!(k.contains("Control_L"));
        assert!(k.contains("Shift_L"));
        assert!(k.contains("[ v, V ]"));
        assert!(k.contains("<LCTL> = 37"));
        assert!(k.contains("<LFSH> = 50"));
        assert!(k.contains("<AB04> = 55"));
        assert!(k.contains("include \"complete\""));
        assert!(!k.contains('\0'));
    }

    #[test]
    fn an_empty_clipboard_restores_nothing() {
        assert_eq!(what_to_restore(&[], vec![]), Restore::Nothing);
    }

    #[test]
    fn every_format_read_is_restored() {
        let offered = [s("image/png"), s("text/plain")];
        // Lus dans un autre ordre : l'ordre offert l'emporte.
        let read = vec![
            (s("text/plain"), Ok(b"abc".to_vec())),
            (s("image/png"), Ok(vec![1, 2, 3])),
        ];
        assert_eq!(
            what_to_restore(&offered, read),
            Restore::Formats(Saved {
                formats: vec![
                    (s("image/png"), vec![1, 2, 3]),
                    (s("text/plain"), b"abc".to_vec())
                ]
            })
        );
    }

    #[test]
    fn only_the_formats_read_in_full_are_restored() {
        // Ruling 9 : un format trop lent, trop gros ou illisible tombe seul ;
        // les autres reviennent, entiers (jamais un format tronqué).
        let offered = [s("text/plain"), s("image/png"), s("text/html")];
        for e in [ReadError::TooSlow, ReadError::TooBig, ReadError::Failed] {
            let read = vec![
                (s("text/plain"), Ok(b"abc".to_vec())),
                (s("image/png"), Err(e)),
                (s("text/html"), Ok(b"<b>abc</b>".to_vec())),
            ];
            assert_eq!(
                what_to_restore(&offered, read),
                Restore::Formats(Saved {
                    formats: vec![
                        (s("text/plain"), b"abc".to_vec()),
                        (s("text/html"), b"<b>abc</b>".to_vec())
                    ]
                }),
                "{e:?}"
            );
        }
    }

    #[test]
    fn an_offered_format_missing_from_the_read_is_dropped() {
        let offered = [s("text/plain"), s("image/png")];
        let read = vec![(s("text/plain"), Ok(b"abc".to_vec()))];
        assert_eq!(
            what_to_restore(&offered, read),
            Restore::Formats(Saved {
                formats: vec![(s("text/plain"), b"abc".to_vec())]
            })
        );
    }

    #[test]
    fn nothing_read_in_full_leaves_the_clipboard_alone() {
        let offered = [s("text/plain"), s("image/png")];
        let read = vec![
            (s("text/plain"), Err(ReadError::TooSlow)),
            (s("image/png"), Err(ReadError::TooBig)),
        ];
        assert_eq!(what_to_restore(&offered, read), Restore::Leave);
        assert_eq!(what_to_restore(&offered, vec![]), Restore::Leave);
    }

    #[test]
    fn a_password_hint_offered_is_always_restored() {
        // Une copie d'un gestionnaire de mots de passe : l'indice revient
        // avec le texte, sinon les historiques garderaient le mot de passe.
        let offered = [s("text/plain"), s(SECRET_HINT.0)];
        let read = vec![
            (s("text/plain"), Ok(b"hunter2".to_vec())),
            (s(SECRET_HINT.0), Ok(b"secret".to_vec())),
        ];
        assert_eq!(
            what_to_restore(&offered, read),
            Restore::Formats(Saved {
                formats: vec![
                    (s("text/plain"), b"hunter2".to_vec()),
                    (s(SECRET_HINT.0), b"secret".to_vec())
                ]
            })
        );
        // L'indice illisible : remis quand même, avec la valeur connue.
        for e in [ReadError::TooSlow, ReadError::TooBig, ReadError::Failed] {
            let read = vec![
                (s("text/plain"), Ok(b"hunter2".to_vec())),
                (s(SECRET_HINT.0), Err(e)),
            ];
            assert_eq!(
                what_to_restore(&offered, read),
                Restore::Formats(Saved {
                    formats: vec![
                        (s("text/plain"), b"hunter2".to_vec()),
                        (s(SECRET_HINT.0), SECRET_HINT.1.to_vec())
                    ]
                }),
                "{e:?}"
            );
        }
        // L'indice seul, sans contenu lu : rien à remettre.
        let read = vec![
            (s("text/plain"), Err(ReadError::TooSlow)),
            (s(SECRET_HINT.0), Ok(b"secret".to_vec())),
        ];
        assert_eq!(what_to_restore(&offered, read), Restore::Leave);
    }

    #[test]
    fn the_save_deadline_is_800_ms() {
        assert_eq!(SAVE_DEADLINE, Duration::from_millis(800));
    }

    fn transient() -> Vec<String> {
        TEXT_MIMES
            .iter()
            .map(|m| m.to_string())
            .chain([SECRET_HINT.0.to_string()])
            .collect()
    }

    #[test]
    fn a_clipboard_keeper_holding_our_text_does_not_stop_the_restore() {
        // Ruling 10 : wl-clip-persist reprend chaque sélection aussitôt,
        // avec nos types exacts (et l'indice secret), dans n'importe quel ordre.
        let mut kept = transient();
        kept.reverse();
        assert!(should_restore(true, false, &[]));
        assert!(should_restore(false, false, &kept));
        assert!(should_restore(false, false, &transient()));
    }

    #[test]
    fn a_real_copy_or_our_next_text_stops_the_restore() {
        // Une copie de l'utilisateur : d'autres types.
        assert!(!should_restore(false, false, &[s("text/plain")]));
        let mut without_hint = transient();
        without_hint.pop();
        assert!(!should_restore(false, false, &without_hint));
        let mut more = transient();
        more.push(s("image/png"));
        assert!(!should_restore(false, false, &more));
        assert!(!should_restore(false, false, &[]));
        // Notre texte suivant l'a remplacé : même forme, mais pas de remise.
        assert!(!should_restore(false, true, &transient()));
    }

    #[test]
    fn the_hyprland_active_window_tells_an_empty_workspace() {
        assert_eq!(
            active_window(r#"{"class":"kitty","address":"0x5f"}"#),
            Target::App(Some("kitty".into()))
        );
        assert_eq!(
            active_window(r#"{"class":"","address":"0x5f"}"#),
            Target::App(None)
        );
        assert_eq!(active_window("{}"), Target::NoWindow);
        assert_eq!(
            active_window(r#"{"class":"","address":""}"#),
            Target::NoWindow
        );
        assert_eq!(active_window("pas du json"), Target::Unknown);
        assert_eq!(active_window("[]"), Target::Unknown);
    }

    #[test]
    fn without_a_wayland_display_nothing_is_tried() {
        assert!(!wants_wayland(None));
        assert!(!wants_wayland(Some("")));
        assert!(wants_wayland(Some("wayland-1")));
    }

    #[test]
    fn the_hyprland_active_window_class_is_read() {
        assert_eq!(
            active_class(r#"{"class":"kitty","title":"~"}"#).as_deref(),
            Some("kitty")
        );
        assert_eq!(active_class(r#"{"class":""}"#), None);
        assert_eq!(active_class("{}"), None);
        assert_eq!(active_class(r#"{"class":3}"#), None);
        assert_eq!(active_class("pas du json"), None);
    }
}
