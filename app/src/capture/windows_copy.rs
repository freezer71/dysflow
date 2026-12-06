//! La source de repli de « Lire la sélection » sous Windows : Ctrl+C simulé,
//! quand UI Automation ne sait pas lire. L'ancien contenu du presse-papiers
//! est gardé avant, puis remis avec les marques transitoires de
//! `windows_paste` (hors de l'historique et du nuage), si personne d'autre
//! n'a écrit depuis la copie.
//!
//! Les règles s'essaient sur tous les systèmes ; le reste est sous
//! `cfg(windows)`.

// Hors de Windows, les règles ne servent qu'aux essais.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::capture::CaptureOutcome;
use crate::dictation::windows_paste::Restore;
use std::time::Duration;

/// L'attente au plus que l'app au premier plan réponde à Ctrl+C.
pub const COPY_WAIT: Duration = Duration::from_millis(250);
/// Le pas de cette attente.
pub const COPY_POLL: Duration = Duration::from_millis(10);

/// Ce que le presse-papiers a montré après Ctrl+C.
#[derive(Clone, PartialEq, Debug)]
pub enum Seen {
    /// Il n'a pas changé : l'app n'a pas copié.
    Unchanged,
    /// Il a changé ; son texte, s'il en a un.
    Copied(Option<String>),
}

pub fn copy_outcome(seen: Seen) -> CaptureOutcome {
    match seen {
        Seen::Unchanged => CaptureOutcome::Unsupported,
        Seen::Copied(Some(text)) if !text.trim().is_empty() => CaptureOutcome::Text(text),
        Seen::Copied(_) => CaptureOutcome::NoSelection,
    }
}

/// L'ancien contenu ne revient que si le presse-papiers est encore celui
/// de la copie lue : `sequence_at_copy`, son compteur à la lecture ;
/// `sequence_now`, au moment de remettre.
pub fn restore_after_copy(sequence_at_copy: u32, sequence_now: u32) -> bool {
    sequence_at_copy == sequence_now
}

/// Ctrl+C ne part que si l'ancien contenu a pu être gardé en entier : un
/// contenu illisible (`Leave`) serait perdu sous la copie.
pub fn may_copy(saved: &Restore) -> bool {
    !matches!(saved, Restore::Leave)
}

/// Le texte de `CF_UNICODETEXT` : de l'UTF-16 jusqu'au premier NUL.
pub fn utf16_text(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(windows)]
pub use system::CtrlC;

#[cfg(windows)]
mod system {
    use super::*;
    use crate::capture::{TextSource, Veto};
    use crate::dictation::system::foreground_is_own;
    use crate::dictation::windows_paste::system::{
        key_down, send_keys, wait_for_release, Board, Open,
    };
    use crate::dictation::windows_paste::{ctrl_chord, CF_UNICODETEXT, VK_C, VK_CONTROL};
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;

    /// Ctrl+C simulé, sur le fil de l'appel (bloquant, comme le veut
    /// `TextSource`).
    #[derive(Clone, Copy, Default)]
    pub struct CtrlC;

    impl TextSource for CtrlC {
        fn name(&self) -> &'static str {
            "Ctrl+C"
        }

        fn outcome(&self) -> CaptureOutcome {
            if foreground_is_own() == Some(true) {
                return CaptureOutcome::Veto(Veto::OwnApp);
            }
            copy()
        }
    }

    fn copy() -> CaptureOutcome {
        let Some(board) = Board::new() else {
            return CaptureOutcome::Unsupported;
        };
        // Maj, Alt ou Windows encore tenu (le raccourci de la lecture) :
        // Ctrl+C deviendrait un autre raccourci.
        if !wait_for_release() {
            return CaptureOutcome::Unsupported;
        }
        let saved = match board.open() {
            Some(open) => open.save(),
            None => return CaptureOutcome::Unsupported,
        };
        if !may_copy(&saved) {
            return CaptureOutcome::Unsupported;
        }
        // Dysflow a pu passer devant pendant l'attente des touches.
        if foreground_is_own() == Some(true) {
            return CaptureOutcome::Veto(Veto::OwnApp);
        }
        // SAFETY : aucun argument ; lit le compteur du presse-papiers.
        let before = unsafe { GetClipboardSequenceNumber() };
        if let Err(why) = send_keys(&ctrl_chord(VK_C, key_down(VK_CONTROL))) {
            eprintln!("dysflow: lire : le raccourci de copie n'a pas pu partir ({why})");
            return CaptureOutcome::Unsupported;
        }
        if !changed_since(before) {
            return copy_outcome(Seen::Unchanged);
        }
        let Some(open) = open_patiently(&board) else {
            eprintln!("dysflow: lire : Ctrl+C : presse-papiers non remis");
            return CaptureOutcome::Unsupported;
        };
        let text = open.read(CF_UNICODETEXT).map(|bytes| utf16_text(&bytes));
        // SAFETY : aucun argument.
        let at_copy = unsafe { GetClipboardSequenceNumber() };
        drop(open);
        put_back(&board, at_copy, &saved);
        copy_outcome(Seen::Copied(text))
    }

    /// Le presse-papiers ouvert, après la copie : l'app qui vient d'écrire
    /// peut le tenir encore ; les essais de `Board::open`, puis une série de
    /// plus, pour ne pas laisser la copie à la place de l'ancien contenu.
    fn open_patiently(board: &Board) -> Option<Open> {
        board.open().or_else(|| board.open())
    }

    /// Attend, `COPY_WAIT` au plus, que le compteur du presse-papiers
    /// quitte `before`.
    fn changed_since(before: u32) -> bool {
        let deadline = std::time::Instant::now() + COPY_WAIT;
        loop {
            // SAFETY : aucun argument.
            if unsafe { GetClipboardSequenceNumber() } != before {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(COPY_POLL);
        }
    }

    /// Remet l'ancien contenu, marqué transitoire, si personne n'a écrit
    /// depuis la copie lue (`at_copy`). Le compteur est relu presse-papiers
    /// ouvert : rien ne peut s'écrire entre la vérification et la remise.
    fn put_back(board: &Board, at_copy: u32, saved: &Restore) {
        let formats = match saved {
            // Écarté avant Ctrl+C (`may_copy`).
            Restore::Leave => return,
            Restore::Nothing => &[][..],
            Restore::Formats(formats) => &formats[..],
        };
        let Some(open) = open_patiently(board) else {
            eprintln!("dysflow: lire : Ctrl+C : presse-papiers non remis");
            return;
        };
        // SAFETY : aucun argument.
        if !restore_after_copy(at_copy, unsafe { GetClipboardSequenceNumber() }) {
            return;
        }
        if open.empty().is_err() {
            return;
        }
        for (format, bytes) in formats {
            let _ = open.set(*format, bytes);
        }
        if !formats.is_empty() {
            open.mark_transient();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::CaptureOutcome;

    #[test]
    fn an_unreadable_clipboard_is_never_overwritten() {
        assert!(!may_copy(&Restore::Leave));
        assert!(may_copy(&Restore::Nothing));
        assert!(may_copy(&Restore::Formats(vec![(13, vec![0, 0])])));
    }

    #[test]
    fn a_copy_that_never_came_is_not_an_answer() {
        assert_eq!(copy_outcome(Seen::Unchanged), CaptureOutcome::Unsupported);
        assert_eq!(
            copy_outcome(Seen::Copied(None)),
            CaptureOutcome::NoSelection
        );
        assert_eq!(
            copy_outcome(Seen::Copied(Some("Salut".into()))),
            CaptureOutcome::Text("Salut".into())
        );
    }

    #[test]
    fn the_clipboard_comes_back_only_if_nobody_wrote_after_the_copy() {
        assert!(restore_after_copy(41, 41));
        assert!(!restore_after_copy(41, 42));
    }

    #[test]
    fn the_copied_text_stops_at_its_nul() {
        let bytes: Vec<u8> = [0x53u16, 0xE9, 0, 0x78]
            .iter()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(utf16_text(&bytes), "Sé");
        assert_eq!(utf16_text(&[]), "");
    }
}
