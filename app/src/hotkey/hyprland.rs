//! Hyprland : son portail (xdg-desktop-portal-hyprland) n'ouvre aucune
//! fenêtre et ignore le déclencheur proposé ; une touche ne déclenche le
//! raccourci de l'app que par une liaison `global` dans la config de
//! Hyprland, de nom `<app id>:<id du raccourci>`, une par action. L'app ne
//! l'écrit jamais : la ligne de chaque action des réglages la montre, à
//! copier. Du code pur, sans `cfg` : essayé sur tous les systèmes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::portal::APP_ID;
use super::{Action, Hotkey, Key};

/// La syntaxe de la config de Hyprland présente.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HyprSyntax {
    /// `hyprland.conf` : `bind = CTRL ALT, D, global, …`.
    Classic,
    /// `hyprland.lua` (Hyprland ≥ 0.56) : `hl.bind("CTRL + ALT + D", …)`.
    Lua,
}

/// La session est-elle sous Hyprland ? `HYPRLAND_INSTANCE_SIGNATURE` posé,
/// ou `XDG_CURRENT_DESKTOP` qui nomme Hyprland.
pub fn is_hyprland(env: impl Fn(&str) -> Option<OsString>) -> bool {
    let set = |name: &str| env(name).is_some_and(|v| !v.is_empty());
    set("HYPRLAND_INSTANCE_SIGNATURE")
        || env("XDG_CURRENT_DESKTOP").is_some_and(|desktops| {
            desktops
                .to_string_lossy()
                .split(':')
                .any(|d| d.eq_ignore_ascii_case("hyprland"))
        })
}

/// Le dossier de la config : `$XDG_CONFIG_HOME/hypr` si la variable est un
/// chemin absolu, sinon `<home>/.config/hypr`.
pub fn config_dir(
    env: impl Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    match env("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(config) if config.is_absolute() => Some(config.join("hypr")),
        _ => home.map(|home| home.join(".config").join("hypr")),
    }
}

/// Sous Hyprland, la syntaxe de sa config : Lua si `hyprland.lua` existe
/// dans `config_dir`, sinon la classique. `None` hors de Hyprland.
pub fn detect(
    env: impl Fn(&str) -> Option<OsString>,
    home: Option<PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> Option<HyprSyntax> {
    if !is_hyprland(&env) {
        return None;
    }
    let lua = config_dir(&env, home).is_some_and(|dir| exists(&dir.join("hyprland.lua")));
    Some(if lua {
        HyprSyntax::Lua
    } else {
        HyprSyntax::Classic
    })
}

/// La syntaxe de la session en cours : les vraies variables, le vrai
/// dossier. Seul le vrai portail l'appelle, hors du fil de l'interface :
/// jamais un essai.
pub fn system_syntax() -> Option<HyprSyntax> {
    detect(|k| std::env::var_os(k), std::env::home_dir(), Path::exists)
}

/// La ligne à ajouter à la config pour que `combo` déclenche `action`, dans
/// la syntaxe Lua ou classique.
pub fn hyprland_line(action: Action, combo: &Hotkey, lua: bool) -> String {
    let mut parts: Vec<String> = [
        (combo.ctrl, "CTRL"),
        (combo.alt, "ALT"),
        (combo.shift, "SHIFT"),
        (combo.super_key, "SUPER"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| name.to_string())
    .collect();
    let key = match combo.key {
        Key::Letter(c) => c.to_ascii_uppercase().to_string(),
        Key::Digit(n) => n.to_string(),
        Key::F(n) => format!("F{n}"),
        Key::Space => "SPACE".to_string(),
        Key::Escape => "ESCAPE".to_string(),
    };
    let name = format!("{APP_ID}:{}", action.portal_id());
    if lua {
        parts.push(key);
        format!(
            "hl.bind(\"{}\", hl.dsp.global(\"{name}\"))",
            parts.join(" + ")
        )
    } else {
        format!("bind = {}, {key}, global, {name}", parts.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(text: &str) -> Hotkey {
        Hotkey::parse(text).unwrap()
    }

    fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |k: &str| {
            pairs
                .iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn the_classic_line_uses_hyprland_key_names() {
        let line = |text: &str| hyprland_line(Action::Dictate, &combo(text), false);
        assert_eq!(
            line("Ctrl+Alt+D"),
            "bind = CTRL ALT, D, global, org.koumalabs.Dysflow:dicter"
        );
        assert_eq!(
            line("Super+Shift+F5"),
            "bind = SHIFT SUPER, F5, global, org.koumalabs.Dysflow:dicter"
        );
        assert_eq!(
            line("Alt+k"),
            "bind = ALT, K, global, org.koumalabs.Dysflow:dicter"
        );
        assert_eq!(
            line("Ctrl+7"),
            "bind = CTRL, 7, global, org.koumalabs.Dysflow:dicter"
        );
        assert_eq!(
            line("Ctrl+Space"),
            "bind = CTRL, SPACE, global, org.koumalabs.Dysflow:dicter"
        );
    }

    #[test]
    fn the_lua_line_joins_with_plus() {
        let line = |text: &str| hyprland_line(Action::Dictate, &combo(text), true);
        assert_eq!(
            line("Ctrl+Alt+D"),
            r#"hl.bind("CTRL + ALT + D", hl.dsp.global("org.koumalabs.Dysflow:dicter"))"#
        );
        assert_eq!(
            line("Super+Shift+F5"),
            r#"hl.bind("SHIFT + SUPER + F5", hl.dsp.global("org.koumalabs.Dysflow:dicter"))"#
        );
        assert_eq!(
            line("Alt+k"),
            r#"hl.bind("ALT + K", hl.dsp.global("org.koumalabs.Dysflow:dicter"))"#
        );
        assert_eq!(
            line("Ctrl+7"),
            r#"hl.bind("CTRL + 7", hl.dsp.global("org.koumalabs.Dysflow:dicter"))"#
        );
        assert_eq!(
            line("Ctrl+Space"),
            r#"hl.bind("CTRL + SPACE", hl.dsp.global("org.koumalabs.Dysflow:dicter"))"#
        );
    }

    /// La même forme que la ligne de la dictée, l'identifiant de l'action
    /// changé.
    #[test]
    fn hyprland_gets_one_line_per_action() {
        let space = combo("Ctrl+Alt+Space");
        assert_eq!(
            hyprland_line(Action::ReadSelection, &space, false),
            "bind = CTRL ALT, SPACE, global, org.koumalabs.Dysflow:lire"
        );
        assert_eq!(
            hyprland_line(Action::ToggleReader, &combo("Ctrl+Alt+S"), false),
            "bind = CTRL ALT, S, global, org.koumalabs.Dysflow:lecteur"
        );
        assert_eq!(
            hyprland_line(Action::ReadSelection, &space, true),
            r#"hl.bind("CTRL + ALT + SPACE", hl.dsp.global("org.koumalabs.Dysflow:lire"))"#
        );
    }

    #[test]
    fn hyprland_is_told_by_its_signature_or_the_desktop_name() {
        assert!(is_hyprland(vars(&[(
            "HYPRLAND_INSTANCE_SIGNATURE",
            "abc_1"
        )])));
        assert!(is_hyprland(vars(&[("XDG_CURRENT_DESKTOP", "Hyprland")])));
        // Une liste de bureaux, séparés par `:`.
        assert!(is_hyprland(vars(&[(
            "XDG_CURRENT_DESKTOP",
            "Hyprland:wlroots"
        )])));
        assert!(!is_hyprland(vars(&[("XDG_CURRENT_DESKTOP", "KDE")])));
        assert!(!is_hyprland(vars(&[("XDG_CURRENT_DESKTOP", "GNOME")])));
        assert!(!is_hyprland(vars(&[])));
        // Posée mais vide : pas de Hyprland.
        assert!(!is_hyprland(vars(&[("HYPRLAND_INSTANCE_SIGNATURE", "")])));
    }

    // Chemins Unix dans les essais : sous Windows, « /x/cfg » n'est pas absolu,
    // et ce code XDG ne sert que sous Linux.
    #[cfg(unix)]
    #[test]
    fn the_config_dir_follows_xdg_config_home() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            config_dir(vars(&[("XDG_CONFIG_HOME", "/x/cfg")]), home.clone()),
            Some("/x/cfg/hypr".into())
        );
        assert_eq!(
            config_dir(vars(&[("XDG_CONFIG_HOME", "cfg")]), home.clone()),
            Some("/home/u/.config/hypr".into())
        );
        assert_eq!(
            config_dir(vars(&[]), home),
            Some("/home/u/.config/hypr".into())
        );
        assert_eq!(config_dir(vars(&[]), None), None);
    }

    // Chemins Unix dans les essais : sous Windows, « /x/cfg » n'est pas absolu,
    // et ce code XDG ne sert que sous Linux.
    #[cfg(unix)]
    #[test]
    fn a_lua_config_says_lua_otherwise_classic() {
        let hypr = vars(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc_1")]);
        let home = || Some(PathBuf::from("/home/u"));
        let lua = Path::new("/home/u/.config/hypr/hyprland.lua");
        assert_eq!(detect(&hypr, home(), |p| p == lua), Some(HyprSyntax::Lua));
        assert_eq!(detect(&hypr, home(), |_| false), Some(HyprSyntax::Classic));
        // Un `hyprland.lua` ailleurs ne compte pas.
        assert_eq!(
            detect(
                vars(&[
                    ("HYPRLAND_INSTANCE_SIGNATURE", "abc_1"),
                    ("XDG_CONFIG_HOME", "/x/cfg")
                ]),
                home(),
                |p| p == lua
            ),
            Some(HyprSyntax::Classic)
        );
        // Sans maison connue : la classique, la plus répandue.
        assert_eq!(detect(&hypr, None, |_| true), Some(HyprSyntax::Classic));
        // Hors de Hyprland : rien, et aucun fichier n'est regardé.
        assert_eq!(
            detect(vars(&[("XDG_CURRENT_DESKTOP", "KDE")]), home(), |_| panic!(
                "aucun fichier regardé hors de Hyprland"
            )),
            None
        );
    }
}
