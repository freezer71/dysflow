//! La première source de « Lire la sélection » sous Windows : UI Automation,
//! comme l'accessibilité du Mac. Elle lit la sélection de l'élément qui a le
//! focus (`TextPattern`) sans toucher au presse-papiers ni au clavier.
//!
//! La décision (`uia_outcome`) s'essaie sur tous les systèmes ; la lecture
//! elle-même est sous `cfg(windows)`.

// Hors de Windows, la décision ne sert qu'aux essais.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::capture::{CaptureOutcome, Veto};

/// Ce que UI Automation dit de l'élément qui a le focus.
#[derive(Clone, PartialEq, Debug)]
pub struct Focused {
    /// L'élément est à Dysflow.
    pub own_process: bool,
    /// Un champ de mot de passe.
    pub password: bool,
    /// Les textes sélectionnés, joints par `\n` ; `None` : l'élément n'offre
    /// pas de `TextPattern`.
    pub selection: Option<String>,
}

/// La réponse de la source. `None` : pas d'élément au focus, ou UI
/// Automation en panne.
pub fn uia_outcome(focus: Option<Focused>) -> CaptureOutcome {
    let Some(focus) = focus else {
        return CaptureOutcome::Unsupported;
    };
    if focus.own_process {
        return CaptureOutcome::Veto(Veto::OwnApp);
    }
    if focus.password {
        return CaptureOutcome::Veto(Veto::Secure);
    }
    match focus.selection {
        None => CaptureOutcome::Unsupported,
        Some(text) if text.trim().is_empty() => CaptureOutcome::NoSelection,
        Some(text) => CaptureOutcome::Text(text),
    }
}

#[cfg(windows)]
pub use system::Uia;

#[cfg(windows)]
mod system {
    use super::*;
    use crate::capture::TextSource;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
    };

    /// UI Automation : à chaque appel, un fil à lui dans l'appartement
    /// multithread de COM, ouvert et refermé par ce fil ; rien ne reste
    /// après la réponse.
    #[derive(Clone, Copy, Default)]
    pub struct Uia;

    impl TextSource for Uia {
        fn name(&self) -> &'static str {
            "UIA"
        }

        fn outcome(&self) -> CaptureOutcome {
            let spawned = std::thread::Builder::new()
                .name("dysflow-uia".into())
                .spawn(focused_in_apartment);
            let focus = match spawned {
                Ok(thread) => thread.join().unwrap_or(None),
                Err(why) => {
                    eprintln!("dysflow: lire : UIA : le fil n'a pas pu partir ({why})");
                    None
                }
            };
            uia_outcome(focus)
        }
    }

    /// Sur le fil de l'appel : l'appartement ouvert, l'élément lu, puis
    /// l'appartement refermé (s'il a été ouvert ici), une fois chaque objet
    /// COM rendu.
    fn focused_in_apartment() -> Option<Focused> {
        // SAFETY : premier appel COM de ce fil neuf ; équilibré par
        // `CoUninitialize` plus bas, seulement s'il a réussi.
        let opened = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if opened.is_err() {
            eprintln!("dysflow: lire : UIA : CoInitializeEx 0x{:08X}", opened.0);
            return None;
        }
        let focus = match focused() {
            Ok(focus) => Some(focus),
            Err(why) => {
                eprintln!("dysflow: lire : UIA : 0x{:08X}", why.code().0);
                None
            }
        };
        // SAFETY : l'appartement ouvert plus haut sur ce fil ; plus aucun
        // objet COM n'est vivant (rendus à la fin de `focused`).
        unsafe { CoUninitialize() };
        focus
    }

    /// L'élément qui a le focus : son processus, s'il est un mot de passe,
    /// et sa sélection.
    fn focused() -> windows::core::Result<Focused> {
        // SAFETY : appels COM sur un fil dans l'appartement multithread ;
        // les objets rendus sont libérés à leur `Drop`, avant la fermeture.
        unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let element = automation.GetFocusedElement()?;
            let own_process = element.CurrentProcessId()? as u32 == GetCurrentProcessId();
            let password = element.CurrentIsPassword()?.as_bool();
            // Ni le processus ni le mot de passe ne laissent lire : la
            // sélection n'est même pas demandée.
            if own_process || password {
                return Ok(Focused {
                    own_process,
                    password,
                    selection: None,
                });
            }
            // Sans `TextPattern`, UI Automation rend un pointeur nul : une
            // erreur ici, `None` pour la décision.
            let selection =
                match element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                    Ok(pattern) => Some(selection_of(&pattern)?),
                    Err(_) => None,
                };
            Ok(Focused {
                own_process,
                password,
                selection,
            })
        }
    }

    /// Les textes des plages sélectionnées, joints par `\n`.
    unsafe fn selection_of(pattern: &IUIAutomationTextPattern) -> windows::core::Result<String> {
        // SAFETY : le motif vit pendant l'appel ; mêmes règles que `focused`.
        unsafe {
            let ranges = pattern.GetSelection()?;
            let mut texts = Vec::new();
            for index in 0..ranges.Length()? {
                texts.push(ranges.GetElement(index)?.GetText(-1)?.to_string());
            }
            Ok(texts.join("\n"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{CaptureOutcome, Veto};

    #[test]
    fn uia_answers_like_the_mac_accessibility() {
        let f = |own, password, selection: Option<&str>| {
            Some(Focused {
                own_process: own,
                password,
                selection: selection.map(str::to_owned),
            })
        };
        assert_eq!(uia_outcome(None), CaptureOutcome::Unsupported);
        assert_eq!(
            uia_outcome(f(true, false, Some("x"))),
            CaptureOutcome::Veto(Veto::OwnApp)
        );
        assert_eq!(
            uia_outcome(f(false, true, Some("x"))),
            CaptureOutcome::Veto(Veto::Secure)
        );
        assert_eq!(
            uia_outcome(f(false, false, None)),
            CaptureOutcome::Unsupported
        );
        assert_eq!(
            uia_outcome(f(false, false, Some("  "))),
            CaptureOutcome::NoSelection
        );
        assert_eq!(
            uia_outcome(f(false, false, Some("Bonjour"))),
            CaptureOutcome::Text("Bonjour".into())
        );
    }
}
