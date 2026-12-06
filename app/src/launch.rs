//! Les arguments de la ligne de commande : le mode du lancement et le
//! fichier à ouvrir, puis l'ordre à passer à l'instance en cours.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use crate::instance::protocol::{Answer, Order};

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
    /// Lire la sélection à voix haute.
    ReadSelection,
    /// Montrer ou masquer le lecteur.
    ToggleReader,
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
                Some("--lire") => Some(Mode::ReadSelection),
                Some("--lecteur") => Some(Mode::ToggleReader),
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
            (Mode::ReadSelection, _) => Some(Order::ReadSelection),
            (Mode::ToggleReader, _) => Some(Order::ToggleReader),
            (Mode::Background, _) => None,
        }
    }
}

/// Le résultat de l'élection de l'instance unique, vu par le démarrage ;
/// `P` est l'instance gagnée (`instance::Primary`), `S` ce qui joint
/// l'instance en cours (`instance::Secondary`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Election<P, S> {
    /// Ce lancement est l'instance unique.
    Primary(P),
    /// Une instance vit déjà.
    Secondary(S),
    /// Aucune instance unique : le Mac, ou l'élection impossible.
    Alone,
}

/// Ce que fait ce lancement, une fois l'élection faite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start<P, S> {
    /// Démarrer l'app, avec l'instance unique s'il y en a une.
    Run(Option<P>),
    /// Passer l'ordre à l'instance en cours, puis sortir selon `outcome`.
    Send(S, Order),
    /// Sortir aussitôt avec ce code, et ce message s'il y en a un.
    Exit(i32, Option<String>),
}

/// La décision du démarrage. Une seconde instance passe son ordre (sans
/// ordre, `--en-fond`, elle n'a rien à faire) ; la première démarre, sauf
/// pour annuler une dictée : sans instance en cours, aucune ne tourne.
pub fn start<P, S>(launch: &Launch, election: Election<P, S>) -> Start<P, S> {
    let primary = match election {
        Election::Secondary(secondary) => {
            return match launch.order() {
                Some(order) => send_or_refuse(secondary, order),
                None => Start::Exit(0, None),
            }
        }
        Election::Primary(primary) => Some(primary),
        Election::Alone => None,
    };
    match launch.mode {
        Mode::CancelDictation => Start::Exit(0, None),
        _ => Start::Run(primary),
    }
}

/// L'ordre part, sauf un chemin resté relatif (`std::path::absolute` a pu
/// échouer, et `Launch::order` le rend alors tel quel) : l'autre instance le
/// lirait dans son propre dossier courant.
pub fn send_or_refuse<P, S>(secondary: S, order: Order) -> Start<P, S> {
    match &order {
        Order::Open(path) if !path.is_absolute() => Start::Exit(
            1,
            Some(dysflow::tr!(
                en = "Cannot find the full path of {}",
                fr = "Impossible de trouver le chemin complet de {}",
                path.display()
            )),
        ),
        _ => Start::Send(secondary, order),
    }
}

/// Ce que fait une seconde instance de la réponse de la première : le code
/// de sortie, et le message à montrer s'il y en a un.
pub fn outcome(result: io::Result<Answer>) -> (i32, Option<String>) {
    match result {
        Ok(Answer::Ok) => (0, None),
        Ok(Answer::Unavailable) => (
            1,
            Some(
                dysflow::tr!(
                    "Dictation is not available yet in this version of Dysflow",
                    "La dictée n'est pas encore disponible dans cette version de Dysflow"
                )
                .into(),
            ),
        ),
        Ok(Answer::Version(_)) => (
            1,
            Some(
                dysflow::tr!(
                    "Another version of Dysflow is already running: quit it, then try again",
                    "Une autre version de Dysflow tourne déjà : quittez-la, puis relancez"
                )
                .into(),
            ),
        ),
        Ok(Answer::Error(message)) => (1, Some(message)),
        Err(_) => (
            1,
            Some(dysflow::tr!("Dysflow is not responding", "Dysflow ne répond pas").into()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::i18n::{with_ui_lang, UiLang};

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
        assert_eq!(parse(args(&["--lire"])).unwrap().mode, Mode::ReadSelection);
        assert_eq!(
            parse(args(&["--lecteur"])).unwrap().mode,
            Mode::ToggleReader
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
        assert!(parse(args(&["--lire", "a.pdf"])).is_err());
        assert!(parse(args(&["--lecteur", "a.pdf"])).is_err());
        assert!(parse(args(&["--lire", "--lecteur"])).is_err());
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
        assert_eq!(
            parse(args(&["--lire"])).unwrap().order(),
            Some(Order::ReadSelection)
        );
        assert_eq!(
            parse(args(&["--lecteur"])).unwrap().order(),
            Some(Order::ToggleReader)
        );
    }

    #[test]
    fn a_secondary_says_what_went_wrong() {
        with_ui_lang(UiLang::Fr, || {
            assert_eq!(outcome(Ok(Answer::Ok)), (0, None));
            let (code, msg) = outcome(Ok(Answer::Unavailable));
            assert_eq!(code, 1);
            assert!(msg.unwrap().contains("pas encore disponible"));
            assert!(outcome(Ok(Answer::Version(2)))
                .1
                .unwrap()
                .contains("autre version"));
            // Une instance d'avant les ordres de lecture répond `version 1`.
            let (code, msg) = outcome(Ok(Answer::Version(1)));
            assert_eq!(code, 1);
            assert!(msg.unwrap().contains("autre version"));
            assert_eq!(
                outcome(Ok(Answer::Error("x".into()))),
                (1, Some("x".into()))
            );
            let timeout = std::io::Error::from(std::io::ErrorKind::TimedOut);
            assert!(outcome(Err(timeout)).1.unwrap().contains("ne répond pas"));
        });
        with_ui_lang(UiLang::En, || {
            assert!(outcome(Ok(Answer::Unavailable))
                .1
                .unwrap()
                .contains("not available yet"));
            assert!(outcome(Ok(Answer::Version(2)))
                .1
                .unwrap()
                .contains("Another version"));
            let refused = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
            assert!(outcome(Err(refused)).1.unwrap().contains("not responding"));
        });
    }

    fn launch(list: &[&str]) -> Launch {
        parse(args(list)).unwrap()
    }

    #[test]
    fn a_secondary_passes_its_order_or_leaves() {
        let second = || Election::<(), _>::Secondary("joignable");
        assert_eq!(
            start(&launch(&[]), second()),
            Start::Send("joignable", Order::Show)
        );
        assert_eq!(
            start(&launch(&["--dicter"]), second()),
            Start::Send("joignable", Order::Dictate)
        );
        assert_eq!(
            start(&launch(&["--dicter-annuler"]), second()),
            Start::Send("joignable", Order::CancelDictation)
        );
        assert_eq!(
            start(&launch(&["--lire"]), second()),
            Start::Send("joignable", Order::ReadSelection)
        );
        assert_eq!(
            start(&launch(&["--lecteur"]), second()),
            Start::Send("joignable", Order::ToggleReader)
        );
        // `--en-fond` alors qu'une instance vit : rien à faire.
        assert_eq!(
            start(&launch(&["--en-fond"]), second()),
            Start::Exit(0, None)
        );
        let open = start(&launch(&["notes.pdf"]), second());
        let expected = std::env::current_dir().unwrap().join("notes.pdf");
        assert_eq!(open, Start::Send("joignable", Order::Open(expected)));
    }

    #[test]
    fn a_relative_path_is_never_sent() {
        // Le repli de `std::path::absolute` : un chemin resté relatif se
        // lirait dans le dossier courant de l'autre instance.
        let relative = Order::Open("notes.pdf".into());
        with_ui_lang(UiLang::Fr, || {
            let Start::Exit(1, Some(message)) =
                send_or_refuse::<(), _>("joignable", relative.clone())
            else {
                panic!("un chemin relatif ne part pas");
            };
            assert!(message.contains("notes.pdf"), "{message}");
        });
        assert_eq!(
            send_or_refuse::<(), _>("joignable", Order::Open(absolute_example())),
            Start::Send("joignable", Order::Open(absolute_example()))
        );
    }

    /// Un chemin absolu pour le système qui exécute le test.
    fn absolute_example() -> std::path::PathBuf {
        if cfg!(windows) {
            r"C:\Users\u\notes.pdf".into()
        } else {
            "/home/u/notes.pdf".into()
        }
    }

    #[test]
    fn the_first_instance_runs_except_to_cancel() {
        let cases: [(Election<&str, ()>, Option<&str>); 2] = [
            (Election::Primary("gagnée"), Some("gagnée")),
            (Election::Alone, None),
        ];
        for (election, kept) in cases {
            for list in [
                &[][..],
                &["a.pdf"],
                &["--en-fond"],
                &["--dicter"],
                &["--lire"],
                &["--lecteur"],
            ] {
                assert_eq!(
                    start(&launch(list), election.clone()),
                    Start::Run(kept),
                    "{list:?}"
                );
            }
            // Rien à annuler : aucune dictée ne tourne sans instance.
            assert_eq!(
                start(&launch(&["--dicter-annuler"]), election),
                Start::Exit(0, None)
            );
        }
    }
}
