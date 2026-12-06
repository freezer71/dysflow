//! Les trois actions que commande un raccourci global : dicter, lire la
//! sélection, afficher ou masquer le lecteur. Chacune a son identifiant de
//! portail, sa commande en ligne, sa combinaison par défaut et son réglage.

use dysflow::reader::settings::{SettingsPatch, SettingsView};

use super::Hotkey;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Action {
    Dictate,
    ReadSelection,
    ToggleReader,
}

impl Action {
    pub const ALL: [Action; 3] = [Action::Dictate, Action::ReadSelection, Action::ToggleReader];

    /// L'identifiant de la liaison auprès du portail du bureau.
    pub fn portal_id(self) -> &'static str {
        match self {
            Action::Dictate => "dicter",
            Action::ReadSelection => "lire",
            Action::ToggleReader => "lecteur",
        }
    }

    /// La commande qu'un raccourci du bureau lance.
    pub fn command(self) -> &'static str {
        match self {
            Action::Dictate => "--dicter",
            Action::ReadSelection => "--lire",
            Action::ToggleReader => "--lecteur",
        }
    }

    /// La combinaison d'un réglage vierge.
    pub fn default_combo(self) -> Hotkey {
        let text = match self {
            Action::Dictate => "Ctrl+Alt+D",
            Action::ReadSelection => "Ctrl+Alt+Space",
            Action::ToggleReader => "Ctrl+Alt+S",
        };
        Hotkey::parse(text).expect("la combinaison par défaut se lit")
    }

    pub fn title(self) -> &'static str {
        match self {
            Action::Dictate => dysflow::tr!("Dictate", "Dicter"),
            Action::ReadSelection => dysflow::tr!("Read the selection", "Lire la sélection"),
            Action::ToggleReader => {
                dysflow::tr!("Show / hide the reader", "Afficher / masquer le lecteur")
            }
        }
    }

    /// La combinaison écrite dans les réglages pour cette action.
    pub fn setting(self, view: &SettingsView) -> &str {
        match self {
            Action::Dictate => &view.dictation_shortcut,
            Action::ReadSelection => &view.read_shortcut,
            Action::ToggleReader => &view.reader_shortcut,
        }
    }

    /// Le portail a-t-il déjà proposé le raccourci de cette action ?
    pub fn offered(self, view: &SettingsView) -> bool {
        match self {
            Action::Dictate => view.dictation_shortcut_offered,
            Action::ReadSelection => view.read_shortcut_offered,
            Action::ToggleReader => view.reader_shortcut_offered,
        }
    }

    /// Le portail a-t-il déjà accepté le raccourci de cette action ?
    pub fn bound(self, view: &SettingsView) -> bool {
        match self {
            Action::Dictate => view.dictation_shortcut_bound,
            Action::ReadSelection => view.read_shortcut_bound,
            Action::ToggleReader => view.reader_shortcut_bound,
        }
    }

    /// Le changement de réglage qui note le raccourci de cette action
    /// proposé par le portail (ou non).
    pub fn offered_patch(self, on: bool) -> SettingsPatch {
        let on = Some(on);
        match self {
            Action::Dictate => SettingsPatch {
                dictation_shortcut_offered: on,
                ..Default::default()
            },
            Action::ReadSelection => SettingsPatch {
                read_shortcut_offered: on,
                ..Default::default()
            },
            Action::ToggleReader => SettingsPatch {
                reader_shortcut_offered: on,
                ..Default::default()
            },
        }
    }

    /// Le changement de réglage qui note le raccourci de cette action
    /// accepté par le portail (ou non).
    pub fn bound_patch(self, on: bool) -> SettingsPatch {
        let on = Some(on);
        match self {
            Action::Dictate => SettingsPatch {
                dictation_shortcut_bound: on,
                ..Default::default()
            },
            Action::ReadSelection => SettingsPatch {
                read_shortcut_bound: on,
                ..Default::default()
            },
            Action::ToggleReader => SettingsPatch {
                reader_shortcut_bound: on,
                ..Default::default()
            },
        }
    }

    /// Le changement de réglage qui écrit `combo` pour cette action.
    pub fn patch(self, combo: &Hotkey) -> SettingsPatch {
        let text = Some(combo.to_string());
        match self {
            Action::Dictate => SettingsPatch {
                dictation_shortcut: text,
                ..Default::default()
            },
            Action::ReadSelection => SettingsPatch {
                read_shortcut: text,
                ..Default::default()
            },
            Action::ToggleReader => SettingsPatch {
                reader_shortcut: text,
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::config::Config;

    #[test]
    fn each_action_has_its_id_command_and_default() {
        assert_eq!(
            Action::ALL.map(Action::portal_id),
            ["dicter", "lire", "lecteur"]
        );
        assert_eq!(
            Action::ALL.map(Action::command),
            ["--dicter", "--lire", "--lecteur"]
        );
        assert_eq!(Action::Dictate.default_combo().to_string(), "Ctrl+Alt+D");
        assert_eq!(
            Action::ReadSelection.default_combo().to_string(),
            "Ctrl+Alt+Space"
        );
        assert_eq!(
            Action::ToggleReader.default_combo().to_string(),
            "Ctrl+Alt+S"
        );
    }

    #[test]
    fn each_action_reads_and_writes_its_own_setting() {
        let mut view = SettingsView::of(&Config::default());
        view.read_shortcut = "Ctrl+Alt+L".into();
        assert_eq!(Action::ReadSelection.setting(&view), "Ctrl+Alt+L");
        let combo = Hotkey::parse("Ctrl+Alt+R").unwrap();
        assert_eq!(
            Action::ToggleReader
                .patch(&combo)
                .reader_shortcut
                .as_deref(),
            Some("Ctrl+Alt+R")
        );
        assert_eq!(Action::ToggleReader.patch(&combo).read_shortcut, None);
    }

    #[test]
    fn each_action_has_its_own_portal_flags() {
        let mut view = SettingsView::of(&Config::default());
        view.read_shortcut_offered = true;
        view.reader_shortcut_bound = true;
        assert_eq!(Action::ALL.map(|a| a.offered(&view)), [false, true, false]);
        assert_eq!(Action::ALL.map(|a| a.bound(&view)), [false, false, true]);
        let offered = Action::ReadSelection.offered_patch(true);
        assert_eq!(offered.read_shortcut_offered, Some(true));
        assert_eq!(offered.dictation_shortcut_offered, None);
        let bound = Action::Dictate.bound_patch(false);
        assert_eq!(bound.dictation_shortcut_bound, Some(false));
        assert_eq!(bound.reader_shortcut_bound, None);
        assert_eq!(
            Action::ToggleReader
                .offered_patch(true)
                .reader_shortcut_offered,
            Some(true)
        );
    }
}
