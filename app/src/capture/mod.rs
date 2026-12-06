//! La chaîne de capture de « Lire la sélection » : une suite de sources
//! interrogées dans l'ordre, et la décision de ce que le lecteur en fait.
//! Module pur : les sources réelles (UI Automation, Ctrl+C simulé, sélection
//! primaire de Linux) l'implémentent ailleurs.

pub mod linux;
pub mod windows_copy;
pub mod windows_uia;

use std::sync::Arc;

/// Ce qu'une source répond quand on lui demande la sélection.
#[derive(Clone, PartialEq, Debug)]
pub enum CaptureOutcome {
    /// Le texte sélectionné.
    Text(String),
    /// La source sait lire et il n'y a rien de sélectionné.
    NoSelection,
    /// La source ne sait pas répondre ici : on passe à la suivante.
    Unsupported,
    /// Lecture interdite.
    Veto(Veto),
}

/// Pourquoi la lecture est interdite.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Veto {
    /// Le focus est dans un champ de mot de passe.
    Secure,
    /// Dysflow lui-même est au premier plan.
    OwnApp,
}

/// Une façon de lire la sélection. Bloquante : à appeler hors du fil de
/// l'interface.
pub trait TextSource: Send + Sync {
    fn name(&self) -> &'static str;
    fn outcome(&self) -> CaptureOutcome;
}

/// Les sources, dans l'ordre où on les interroge.
pub struct CaptureChain {
    sources: Vec<Arc<dyn TextSource>>,
}

impl CaptureChain {
    pub fn new(sources: Vec<Arc<dyn TextSource>>) -> Self {
        Self { sources }
    }

    /// Les noms des sources, dans l'ordre (les essais).
    #[cfg(test)]
    pub fn names(&self) -> Vec<&'static str> {
        self.sources.iter().map(|source| source.name()).collect()
    }

    /// La première réponse autre que `Unsupported` l'emporte. Chaque source
    /// interrogée écrit une ligne au journal, jamais le texte lui-même.
    pub fn capture(&self) -> CaptureOutcome {
        for source in &self.sources {
            let outcome = source.outcome();
            eprintln!("dysflow: lire : {} : {}", source.name(), issue(&outcome));
            if outcome != CaptureOutcome::Unsupported {
                return outcome;
            }
        }
        CaptureOutcome::Unsupported
    }
}

fn issue(outcome: &CaptureOutcome) -> String {
    match outcome {
        CaptureOutcome::Text(text) => format!("texte, {} caractères", text.chars().count()),
        CaptureOutcome::NoSelection => "rien de sélectionné".into(),
        CaptureOutcome::Unsupported => "ne sait pas".into(),
        CaptureOutcome::Veto(Veto::Secure) => "veto : champ sécurisé".into(),
        CaptureOutcome::Veto(Veto::OwnApp) => "veto : Dysflow devant".into(),
    }
}

/// Ce que le Shell fait d'une capture.
#[derive(Clone, PartialEq, Debug)]
pub enum ReadStep {
    /// Ouvrir ce texte dans le lecteur.
    Open(String),
    /// Retomber sur le presse-papiers.
    Clipboard,
    /// Dire pourquoi rien n'est lu.
    Say(&'static str),
}

pub fn read_step(outcome: CaptureOutcome) -> ReadStep {
    match outcome {
        CaptureOutcome::Text(text) => ReadStep::Open(text),
        CaptureOutcome::NoSelection | CaptureOutcome::Unsupported => ReadStep::Clipboard,
        CaptureOutcome::Veto(Veto::Secure) => ReadStep::Say(secure_text()),
        CaptureOutcome::Veto(Veto::OwnApp) => ReadStep::Say(own_app_text()),
    }
}

/// Sans sélection, « Lire la sélection » lit le presse-papiers : marqué
/// secret (`secret`, un gestionnaire de mots de passe), il n'est pas lu.
/// `secret` n'est demandé que si le presse-papiers allait être lu.
pub fn guard_clipboard(outcome: CaptureOutcome, secret: impl FnOnce() -> bool) -> CaptureOutcome {
    let reads_clipboard = matches!(outcome, CaptureOutcome::NoSelection | CaptureOutcome::Unsupported);
    if reads_clipboard && secret() {
        return CaptureOutcome::Veto(Veto::Secure);
    }
    outcome
}

/// Le presse-papiers de ce système est-il marqué secret ? Windows : les
/// marques d'un gestionnaire de mots de passe ; Wayland avec data-control :
/// `x-kde-passwordManagerHint` ; X11 et ailleurs : aucune marque, faux.
/// Bloquant : sur l'exécuteur d'arrière-plan.
pub fn system_clipboard_is_secret() -> bool {
    #[cfg(windows)]
    {
        windows_copy::clipboard_is_secret()
    }
    #[cfg(target_os = "linux")]
    {
        linux::clipboard_is_secret()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}

pub fn secure_text() -> &'static str {
    dysflow::tr!("Secure field: nothing is read", "Champ sécurisé : rien n'est lu")
}

pub fn own_app_text() -> &'static str {
    dysflow::tr!("Dysflow is in front: select text in another app", "Dysflow est devant : sélectionnez du texte dans une autre app")
}

pub fn nothing_text() -> &'static str {
    dysflow::tr!("Select or copy some text", "Sélectionnez ou copiez du texte")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::i18n::{with_ui_lang, UiLang};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Doublure : répond toujours la même chose et compte ses appels.
    struct Fixed {
        name: &'static str,
        outcome: CaptureOutcome,
        calls: AtomicUsize,
    }

    impl Fixed {
        fn new(name: &'static str, outcome: CaptureOutcome) -> Arc<Self> {
            Arc::new(Self { name, outcome, calls: AtomicUsize::new(0) })
        }
        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl TextSource for Fixed {
        fn name(&self) -> &'static str {
            self.name
        }
        fn outcome(&self) -> CaptureOutcome {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.outcome.clone()
        }
    }

    #[test]
    fn the_first_source_that_answers_wins() {
        let a = Fixed::new("a", CaptureOutcome::Unsupported);
        let b = Fixed::new("b", CaptureOutcome::Text("Bonjour".into()));
        let c = Fixed::new("c", CaptureOutcome::Text("jamais".into()));
        let chain = CaptureChain::new(vec![a.clone(), b.clone(), c.clone()]);
        assert_eq!(chain.capture(), CaptureOutcome::Text("Bonjour".into()));
        assert_eq!((a.calls(), b.calls(), c.calls()), (1, 1, 0));
    }

    #[test]
    fn no_selection_and_vetoes_stop_the_chain() {
        for stop in [CaptureOutcome::NoSelection, CaptureOutcome::Veto(Veto::Secure), CaptureOutcome::Veto(Veto::OwnApp)] {
            let next = Fixed::new("copie", CaptureOutcome::Text("x".into()));
            let chain = CaptureChain::new(vec![Fixed::new("uia", stop.clone()), next.clone()]);
            assert_eq!(chain.capture(), stop);
            assert_eq!(next.calls(), 0, "pas de Ctrl+C après une réponse");
        }
    }

    #[test]
    fn each_outcome_becomes_a_step() {
        with_ui_lang(UiLang::Fr, || {
            assert_eq!(read_step(CaptureOutcome::Text("t".into())), ReadStep::Open("t".into()));
            assert_eq!(read_step(CaptureOutcome::NoSelection), ReadStep::Clipboard);
            assert_eq!(read_step(CaptureOutcome::Unsupported), ReadStep::Clipboard);
            assert_eq!(read_step(CaptureOutcome::Veto(Veto::Secure)), ReadStep::Say("Champ sécurisé : rien n'est lu"));
            assert_eq!(read_step(CaptureOutcome::Veto(Veto::OwnApp)), ReadStep::Say("Dysflow est devant : sélectionnez du texte dans une autre app"));
        });
    }

    #[test]
    fn the_messages_exist_in_both_languages() {
        with_ui_lang(UiLang::En, || {
            assert_eq!(secure_text(), "Secure field: nothing is read");
            assert_eq!(own_app_text(), "Dysflow is in front: select text in another app");
            assert_eq!(nothing_text(), "Select or copy some text");
        });
        with_ui_lang(UiLang::Fr, || assert_eq!(nothing_text(), "Sélectionnez ou copiez du texte"));
    }

    #[test]
    fn a_secret_clipboard_is_never_read_by_the_shortcut() {
        for fallback in [CaptureOutcome::NoSelection, CaptureOutcome::Unsupported] {
            assert_eq!(guard_clipboard(fallback.clone(), || true), CaptureOutcome::Veto(Veto::Secure));
            assert_eq!(guard_clipboard(fallback.clone(), || false), fallback);
        }
        // Une réponse qui ne lit pas le presse-papiers ne le regarde pas.
        for answer in [CaptureOutcome::Text("t".into()), CaptureOutcome::Veto(Veto::OwnApp)] {
            assert_eq!(guard_clipboard(answer.clone(), || panic!("regardé")), answer);
        }
    }

    #[test]
    fn an_empty_chain_reads_the_clipboard() {
        assert_eq!(CaptureChain::new(vec![]).capture(), CaptureOutcome::Unsupported);
    }
}
