//! La présence : l'app reste en fond ou quitte. Règle pure, sans horloge
//! ni hôte : l'appelant passe l'instant courant.

use std::time::{Duration, Instant};

use crate::tray::TrayStatus;

/// Le délai laissé à l'hôte de l'icône pour apparaître ou revenir.
pub const HOST_GRACE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Stay,
    Quit,
    WaitUntil(Instant),
}

pub struct Presence {
    tray: TrayStatus,
    reader_open: bool,
    dictating: bool,
    /// L'instant d'où court le délai d'attente de l'hôte.
    since: Instant,
}

impl Presence {
    pub fn new(tray: TrayStatus, now: Instant) -> Self {
        Self {
            tray,
            reader_open: false,
            dictating: false,
            since: now,
        }
    }

    pub fn set_tray(&mut self, tray: TrayStatus, now: Instant) {
        let enters_wait = match (self.tray, tray) {
            (TrayStatus::Starting, TrayStatus::Starting) => false,
            (_, TrayStatus::Starting) => true,
            // Le passage de `Starting` à `Gone` (pas d'hôte au lancement)
            // garde l'échéance du lancement.
            (TrayStatus::Shown, TrayStatus::Gone) => true,
            _ => false,
        };
        if enters_wait {
            self.since = now;
        }
        self.tray = tray;
    }

    pub fn set_reader_open(&mut self, open: bool) {
        self.reader_open = open;
    }

    pub fn set_dictating(&mut self, on: bool) {
        self.dictating = on;
    }

    /// L'état de l'icône, tel que la présence le tient.
    pub fn tray(&self) -> TrayStatus {
        self.tray
    }

    /// Vrai seulement quand l'icône est affichée : l'app peut vivre sans fenêtre.
    pub fn resident(&self) -> bool {
        self.tray == TrayStatus::Shown
    }

    pub fn verdict(&self, now: Instant) -> Verdict {
        if self.reader_open || self.dictating {
            return Verdict::Stay;
        }
        match self.tray {
            TrayStatus::Shown => Verdict::Stay,
            TrayStatus::Unsupported => Verdict::Quit,
            TrayStatus::Starting | TrayStatus::Gone => {
                let deadline = self.since + HOST_GRACE;
                if now >= deadline {
                    Verdict::Quit
                } else {
                    Verdict::WaitUntil(deadline)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shown_icon_or_an_open_reader_keeps_the_app() {
        let t0 = Instant::now();
        let mut p = Presence::new(TrayStatus::Shown, t0);
        assert_eq!(p.verdict(t0), Verdict::Stay);
        assert!(p.resident());
        p.set_tray(TrayStatus::Unsupported, t0);
        assert_eq!(p.verdict(t0), Verdict::Quit, "le Mac : fermer quitte");
        p.set_reader_open(true);
        assert_eq!(p.verdict(t0), Verdict::Stay);
        p.set_reader_open(false);
        p.set_dictating(true);
        assert_eq!(p.verdict(t0), Verdict::Stay, "une dictée garde l'app");
        assert!(!p.resident());
    }

    #[test]
    fn starting_waits_for_the_host_then_quits() {
        let t0 = Instant::now();
        let mut p = Presence::new(TrayStatus::Starting, t0);
        assert_eq!(
            p.verdict(t0 + Duration::from_secs(5)),
            Verdict::WaitUntil(t0 + HOST_GRACE)
        );
        p.set_tray(TrayStatus::Gone, t0 + Duration::from_secs(3));
        assert_eq!(
            p.verdict(t0 + Duration::from_secs(5)),
            Verdict::WaitUntil(t0 + HOST_GRACE)
        );
        assert_eq!(p.verdict(t0 + HOST_GRACE), Verdict::Quit);
    }

    #[test]
    fn a_lost_host_gets_its_grace_from_the_loss() {
        let t0 = Instant::now();
        let mut p = Presence::new(TrayStatus::Shown, t0);
        let t1 = t0 + Duration::from_secs(600);
        p.set_tray(TrayStatus::Gone, t1);
        assert_eq!(p.verdict(t1), Verdict::WaitUntil(t1 + HOST_GRACE));
        p.set_tray(TrayStatus::Shown, t1 + Duration::from_secs(4));
        assert_eq!(p.verdict(t1 + HOST_GRACE), Verdict::Stay);
    }
}
