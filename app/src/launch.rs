//! Les arguments de la ligne de commande : le mode du lancement et le
//! fichier à ouvrir, puis l'ordre à passer à l'instance en cours.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::instance::protocol::Order;

/// Ce que ce lancement demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Ouvrir la fenêtre (le lancement ordinaire).
    Window,
    /// Démarrer sans fenêtre (le lancement à la connexion).
    Background,
    /// Démarrer la dictée.
    Dictate,
    /// Annuler la dictée en cours.
    CancelDictation,
}

/// Les arguments lus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub mode: Mode,
    pub path: Option<PathBuf>,
}

/// Lit les arguments, sans le nom du programme. Une option au plus ; `--`
/// termine les options ; sans option, le premier argument est le fichier et
/// les suivants sont ignorés.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Launch, String> {
    let mut mode: Option<(Mode, OsString)> = None;
    let mut path: Option<PathBuf> = None;
    let mut options_ended = false;
    for arg in args {
        let option = if options_ended {
            None
        } else {
            match arg.to_str() {
                Some("--") => {
                    options_ended = true;
                    continue;
                }
                Some("--en-fond") => Some(Mode::Background),
                Some("--dicter") => Some(Mode::Dictate),
                Some("--dicter-annuler") => Some(Mode::CancelDictation),
                Some(other) if other.starts_with("--") => {
                    return Err(dysflow::tr!(
                        en = "Unknown option: {}",
                        fr = "Option inconnue : {}",
                        other
                    ));
                }
                _ => None,
            }
        };
        match option {
            Some(chosen) => {
                if let Some((_, first)) = &mode {
                    return Err(dysflow::tr!(
                        en = "Options {} and {} cannot be combined",
                        fr = "Les options {} et {} ne se combinent pas",
                        first.to_string_lossy(),
                        arg.to_string_lossy()
                    ));
                }
                mode = Some((chosen, arg));
            }
            None => {
                if path.is_none() {
                    path = Some(PathBuf::from(arg));
                }
            }
        }
    }
    match (mode, path) {
        (Some((_, option)), Some(path)) => Err(dysflow::tr!(
            en = "Option {} does not take a file: {}",
            fr = "L'option {} n'accepte pas de fichier : {}",
            option.to_string_lossy(),
            path.display()
        )),
        (Some((mode, _)), None) => Ok(Launch { mode, path: None }),
        (None, path) => Ok(Launch {
            mode: Mode::Window,
            path,
        }),
    }
}

impl Launch {
    /// L'ordre à passer à l'instance en cours, s'il y en a un. Un chemin
    /// relatif est résolu ici, dans le dossier courant de ce lancement.
    pub fn order(&self) -> Option<Order> {
        match (self.mode, &self.path) {
            (Mode::Window, None) => Some(Order::Show),
            (Mode::Window, Some(path)) => Some(Order::Open(
                std::path::absolute(path).unwrap_or_else(|_| path.clone()),
            )),
            (Mode::Dictate, _) => Some(Order::Dictate),
            (Mode::CancelDictation, _) => Some(Order::CancelDictation),
            (Mode::Background, _) => None,
        }
    }

    /// Ce lancement ouvre-t-il la fenêtre s'il est la première instance ?
    pub fn opens_window(&self) -> bool {
        matches!(self.mode, Mode::Window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn modes_and_file_are_read() {
        assert_eq!(
            parse(args(&[])).unwrap(),
            Launch {
                mode: Mode::Window,
                path: None
            }
        );
        assert_eq!(
            parse(args(&["notes.pdf", "autre.pdf"])).unwrap().path,
            Some("notes.pdf".into())
        );
        assert_eq!(parse(args(&["--en-fond"])).unwrap().mode, Mode::Background);
        assert_eq!(parse(args(&["--dicter"])).unwrap().mode, Mode::Dictate);
        assert_eq!(
            parse(args(&["--dicter-annuler"])).unwrap().mode,
            Mode::CancelDictation
        );
        assert_eq!(
            parse(args(&["--", "--dicter"])).unwrap().path,
            Some("--dicter".into())
        );
    }

    #[test]
    fn bad_arguments_are_refused() {
        assert!(parse(args(&["--bonjour"]))
            .unwrap_err()
            .contains("--bonjour"));
        assert!(parse(args(&["--dicter", "--en-fond"])).is_err());
        assert!(parse(args(&["--dicter", "a.pdf"])).is_err());
    }

    #[test]
    fn a_relative_path_is_sent_absolute() {
        let launch = parse(args(&["dossier/notes.pdf"])).unwrap();
        let expected = std::env::current_dir().unwrap().join("dossier/notes.pdf");
        assert_eq!(launch.order(), Some(Order::Open(expected)));
        assert_eq!(parse(args(&[])).unwrap().order(), Some(Order::Show));
        assert_eq!(parse(args(&["--en-fond"])).unwrap().order(), None);
        assert_eq!(
            parse(args(&["--dicter"])).unwrap().order(),
            Some(Order::Dictate)
        );
        assert_eq!(
            parse(args(&["--dicter-annuler"])).unwrap().order(),
            Some(Order::CancelDictation)
        );
        assert!(parse(args(&[])).unwrap().opens_window());
        assert!(!parse(args(&["--dicter"])).unwrap().opens_window());
    }
}
