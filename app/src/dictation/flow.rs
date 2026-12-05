//! La marche de la dictée : des entrées, un état, des effets à exécuter.
//!
//! Port de `DictationController.swift` sans fenêtre ni fil. Le contrôleur
//! (GPUI) envoie des `Input`, exécute les `Effect` rendus dans l'ordre, et la
//! pilule dessine `phase()` et `transcript()`.

use dysflow::stt::dictation::Event;

use crate::dictation::deliver::Delivery;
use std::time::Duration;

/// Le message « Texte copié » reste affiché ce temps.
pub const NOTICE: Duration = Duration::from_millis(1800);
/// Un échec reste affiché ce temps.
pub const FAILURE: Duration = Duration::from_secs(4);
/// La pilule se ferme pendant ce temps avant de rendre le texte.
pub const CLOSING: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Hidden,
    /// Le moteur se prépare ; `download` : la fraction si le modèle se télécharge.
    Preparing {
        download: Option<f32>,
    },
    Listening,
    Finishing,
    /// Le texte reste dans la pilule avec « Copier » (le plancher Wayland).
    Holding(String),
    /// La pilule partie, le texte est remis au moyen de saisie (Wayland) ;
    /// sa réponse arrive en `Input::Delivered`.
    Delivering,
    Notice(String),
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    pub committed: String,
    pub pending: String,
}

impl Transcript {
    /// Les deux textes joints, espaces rognées.
    pub fn text(&self) -> String {
        format!("{} {}", self.committed.trim(), self.pending.trim())
            .trim()
            .to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Toggle,
    Cancel,
    ModelMissing,
    Download(f32),
    DownloadFailed(String),
    Engine(Event),
    MicFailed(String),
    Finished(Result<String, String>),
    Copied,
    Timer(u64),
    /// « Copier la dernière dictée » là où le presse-papiers attend un clic
    /// dans l'app (Wayland) : le texte s'ouvre dans la pilule, avec
    /// « Copier ». Sans effet pendant une dictée.
    Hold(String),
    /// La réponse du moyen de saisie à `Effect::Deliver`.
    Delivered(Delivery),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Show,
    Hide,
    PauseReading,
    Download,
    StartEngine,
    StopMic,
    Finish,
    CancelEngine,
    WriteClipboard(String),
    After(Duration, u64),
    Remember(String),
    /// Remettre le texte au moyen de saisie (Wayland) : il le colle, ou le
    /// copie ; la réponse revient en `Input::Delivered`.
    Deliver(String),
}

pub struct Flow {
    clipboard_reachable: bool,
    /// Sans presse-papiers à portée, le texte va au moyen de saisie au lieu
    /// d'attendre « Copier » dans la pilule (`Flow::delivering`).
    delivering: bool,
    /// Le texte remis, gardé jusqu'à `Delivered` : la pilule le reprend si
    /// rien n'a pu s'écrire.
    delivered: Option<String>,
    phase: Phase,
    transcript: Transcript,
    /// Le dernier numéro de minuterie donné ; une minuterie d'un autre numéro
    /// que celui attendu est ignorée.
    serial: u64,
    /// Le numéro attendu pour fermer la pilule (`Notice`, `Failed`).
    shown_timer: u64,
    /// Le numéro de la minuterie `CLOSING` en cours.
    closing_timer: u64,
    closed: bool,
    finished: Option<Result<String, String>>,
    /// La panne du micro qui a fini l'écoute : montrée quand le texte est
    /// rendu (Ruling 16, I4).
    mic_failure: Option<String>,
    ready: bool,
    loading: bool,
    kept: bool,
    load_time: Option<Duration>,
    latency: Option<Duration>,
    memory: Option<u64>,
}

/// Les lignes du journal (`journal`) : l'étape, jamais le texte dicté.
impl Phase {
    pub fn trace(&self) -> String {
        match self {
            Phase::Hidden => "cachée".into(),
            Phase::Preparing { download: None } => "préparation".into(),
            Phase::Preparing { download: Some(f) } => format!("téléchargement {:.0} %", f * 100.0),
            Phase::Listening => "écoute".into(),
            Phase::Finishing => "fin de la parole".into(),
            Phase::Holding(_) => "texte gardé dans la pilule".into(),
            Phase::Delivering => "remise".into(),
            Phase::Notice(message) => format!("avis : {message}"),
            Phase::Failed(message) => format!("échec : {message}"),
        }
    }
}

impl Input {
    /// `None` : une entrée trop fréquente pour le journal (le texte qui
    /// s'écrit, la mémoire, la progression d'un téléchargement, les minuteurs).
    pub fn trace(&self) -> Option<String> {
        Some(match self {
            Input::Toggle => "appui".into(),
            Input::Cancel => "annulation".into(),
            Input::ModelMissing => "modèle absent".into(),
            Input::DownloadFailed(why) => format!("téléchargement refusé : {why}"),
            Input::Engine(Event::Loading) => "moteur : chargement".into(),
            Input::Engine(Event::Loaded(took)) => {
                format!("moteur : chargé en {} ms", took.as_millis())
            }
            Input::Engine(Event::Ready) => "moteur : prêt".into(),
            Input::Engine(Event::Ended { text }) => {
                format!("moteur : fin, {} caractères", text.chars().count())
            }
            Input::Engine(Event::Failed(why)) => format!("moteur : échec : {why}"),
            Input::MicFailed(why) => format!("micro : {why}"),
            Input::Finished(Ok(text)) => {
                format!("texte final, {} caractères", text.chars().count())
            }
            Input::Finished(Err(why)) => format!("texte final : échec : {why}"),
            Input::Copied => "copié".into(),
            Input::Hold(_) => "texte à copier".into(),
            Input::Delivered(delivery) => format!("remise : {delivery:?}"),
            Input::Download(_)
            | Input::Timer(_)
            | Input::Engine(Event::Partial { .. } | Event::Committed { .. } | Event::Memory(_)) => {
                return None
            }
        })
    }
}

impl Flow {
    pub fn new(clipboard_reachable: bool) -> Self {
        Flow {
            clipboard_reachable,
            delivering: false,
            delivered: None,
            phase: Phase::Hidden,
            transcript: Transcript::default(),
            serial: 0,
            shown_timer: 0,
            closing_timer: 0,
            closed: false,
            finished: None,
            mic_failure: None,
            ready: false,
            loading: false,
            kept: false,
            load_time: None,
            latency: None,
            memory: None,
        }
    }

    /// Sans presse-papiers à portée, le texte est remis au moyen de saisie
    /// (`Effect::Deliver`) au lieu d'attendre « Copier ».
    pub fn delivering(mut self) -> Self {
        self.delivering = true;
        self
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    pub fn load_time(&self) -> Option<Duration> {
        self.load_time
    }

    pub fn latency(&self) -> Option<Duration> {
        self.latency
    }

    pub fn memory(&self) -> Option<u64> {
        self.memory
    }

    /// Le modèle est en cours de chargement (le sablier de la pilule).
    pub fn loading(&self) -> bool {
        self.loading
    }

    pub fn input(&mut self, i: Input) -> Vec<Effect> {
        match i {
            Input::Toggle => self.toggle(),
            Input::Cancel => self.cancel(),
            Input::ModelMissing => {
                if matches!(self.phase, Phase::Preparing { download: None }) {
                    self.phase = Phase::Preparing {
                        download: Some(0.0),
                    };
                    vec![Effect::Download]
                } else {
                    vec![]
                }
            }
            Input::Download(f) => match self.phase {
                Phase::Preparing { download: Some(_) } if f >= 1.0 => {
                    self.phase = Phase::Preparing { download: None };
                    vec![Effect::StartEngine]
                }
                Phase::Preparing { download: Some(_) } => {
                    self.phase = Phase::Preparing {
                        download: Some(f.max(0.0)),
                    };
                    vec![]
                }
                _ => vec![],
            },
            Input::DownloadFailed(m) => match self.phase {
                Phase::Preparing { .. } => {
                    let message = dysflow::tr!(
                        en = "The dictation model could not be installed: {}",
                        fr = "Le modèle de dictée n'a pas pu s'installer : {}",
                        m
                    );
                    self.fail(message, vec![Effect::StopMic, Effect::CancelEngine])
                }
                _ => vec![],
            },
            Input::Engine(e) => self.engine(e),
            Input::MicFailed(m) => match self.phase {
                Phase::Preparing { .. } => {
                    let mut out = self.remember();
                    out.push(Effect::CancelEngine);
                    self.fail(m, out)
                }
                // Le micro perdu en pleine écoute finit la dictée comme un
                // second appui : l'énoncé en cours est lu jusqu'au bout,
                // rendu, puis la panne se montre (Ruling 16, I4).
                Phase::Listening => {
                    self.mic_failure = Some(m);
                    self.stop()
                }
                // Pendant `Finishing`, le micro est déjà arrêté : seul compte
                // le texte rendu par `Finished`.
                _ => vec![],
            },
            Input::Finished(r) => {
                if self.phase == Phase::Finishing && self.finished.is_none() {
                    self.finished = Some(r);
                    self.hand_over()
                } else {
                    vec![]
                }
            }
            Input::Copied => match self.phase.clone() {
                Phase::Holding(text) => {
                    let mut out = vec![Effect::Show, Effect::WriteClipboard(text)];
                    out.extend(self.notice());
                    out
                }
                _ => vec![],
            },
            Input::Timer(n) => self.timer(n),
            Input::Hold(text) => match self.phase {
                Phase::Hidden | Phase::Notice(_) | Phase::Failed(_) | Phase::Holding(_) => {
                    // Une ancienne minuterie ne ferme pas le texte gardé.
                    self.serial += 1;
                    self.transcript = Transcript::default();
                    // Déjà retenu : une annulation ne le retient pas de nouveau.
                    self.kept = true;
                    self.phase = Phase::Holding(text);
                    vec![Effect::Show]
                }
                _ => vec![],
            },
            Input::Delivered(d) => self.delivered(d),
        }
    }

    fn toggle(&mut self) -> Vec<Effect> {
        match self.phase {
            Phase::Hidden | Phase::Notice(_) | Phase::Failed(_) | Phase::Holding(_) => {
                self.serial += 1;
                self.transcript = Transcript::default();
                self.closed = false;
                self.finished = None;
                self.mic_failure = None;
                self.ready = false;
                self.loading = false;
                self.kept = false;
                self.load_time = None;
                self.latency = None;
                self.memory = None;
                self.phase = Phase::Preparing { download: None };
                vec![Effect::Show, Effect::PauseReading, Effect::StartEngine]
            }
            Phase::Preparing { .. } => {
                self.phase = Phase::Hidden;
                vec![Effect::StopMic, Effect::CancelEngine, Effect::Hide]
            }
            Phase::Listening => self.stop(),
            // Le texte est déjà parti vers l'app : il n'y a plus rien à
            // annuler, la réponse du moyen de saisie finit la dictée.
            Phase::Finishing | Phase::Delivering => vec![],
        }
    }

    /// La fin de l'écoute : la pilule part, le micro s'arrête, le moteur
    /// lit la fin ; le texte est rendu après `CLOSING`.
    fn stop(&mut self) -> Vec<Effect> {
        self.phase = Phase::Finishing;
        let n = self.next_serial();
        self.closing_timer = n;
        vec![
            Effect::Hide,
            Effect::StopMic,
            Effect::Finish,
            Effect::After(CLOSING, n),
        ]
    }

    fn cancel(&mut self) -> Vec<Effect> {
        if matches!(self.phase, Phase::Hidden | Phase::Delivering) {
            return vec![];
        }
        let mut out = self.remember();
        self.phase = Phase::Hidden;
        self.finished = None;
        self.mic_failure = None;
        out.extend([Effect::StopMic, Effect::CancelEngine, Effect::Hide]);
        out
    }

    /// `Remember` du texte dit, une seule fois par dictée.
    fn remember(&mut self) -> Vec<Effect> {
        let text = self.transcript.text();
        if self.kept || text.is_empty() {
            return vec![];
        }
        self.kept = true;
        vec![Effect::Remember(text)]
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn fail(&mut self, message: String, mut out: Vec<Effect>) -> Vec<Effect> {
        let n = self.next_serial();
        self.shown_timer = n;
        self.phase = Phase::Failed(message);
        out.insert(0, Effect::Show);
        out.push(Effect::After(FAILURE, n));
        out
    }

    fn notice(&mut self) -> Vec<Effect> {
        let n = self.next_serial();
        self.shown_timer = n;
        self.phase = Phase::Notice(copied().to_string());
        vec![Effect::After(NOTICE, n)]
    }

    fn engine(&mut self, e: Event) -> Vec<Effect> {
        if !matches!(
            self.phase,
            Phase::Preparing { .. } | Phase::Listening | Phase::Finishing
        ) {
            return vec![];
        }
        match e {
            Event::Loading => self.loading = true,
            Event::Loaded(d) => {
                self.loading = false;
                self.load_time = Some(d);
            }
            Event::Ready => {
                self.loading = false;
                self.ready = true;
                if matches!(self.phase, Phase::Preparing { .. }) {
                    self.phase = Phase::Listening;
                }
            }
            Event::Partial { committed, pending } => {
                self.transcript = Transcript { committed, pending };
            }
            Event::Committed { delay, .. } => self.latency = Some(delay),
            Event::Memory(b) => self.memory = Some(b),
            Event::Ended { .. } => {}
            Event::Failed(m) => {
                if !self.ready {
                    self.loading = false;
                    let message = dysflow::tr!(
                        en = "Dictation couldn't start: {}",
                        fr = "La dictée n'a pas pu démarrer : {}",
                        m
                    );
                    return self.fail(message, vec![Effect::StopMic, Effect::CancelEngine]);
                }
            }
        }
        vec![]
    }

    fn timer(&mut self, n: u64) -> Vec<Effect> {
        match self.phase {
            Phase::Finishing if n == self.closing_timer => {
                self.closed = true;
                self.hand_over()
            }
            Phase::Notice(_) | Phase::Failed(_) if n == self.shown_timer => {
                self.phase = Phase::Hidden;
                vec![Effect::Hide]
            }
            _ => vec![],
        }
    }

    /// Rend le texte quand la fin de la lecture et la fermeture de la pilule
    /// sont toutes deux arrivées, dans l'ordre qu'on voudra.
    ///
    /// Une fin en échec rend le texte déjà écrit comme une fin réussie ;
    /// sans texte, elle dit que la dictée n'a pas pu se terminer (Ruling 16,
    /// I1). Après un micro perdu, sa panne se montre à la place du message
    /// « Texte copié » ou d'une pilule qui part sans rien dire (I4).
    fn hand_over(&mut self) -> Vec<Effect> {
        if !self.closed || self.finished.is_none() {
            return vec![];
        }
        let failure = self.mic_failure.take();
        let text = match self.finished.take() {
            Some(Ok(text)) => text.trim().to_string(),
            Some(Err(m)) => {
                let written = self.transcript.text().trim().to_string();
                if written.is_empty() {
                    let message = failure.unwrap_or_else(|| {
                        dysflow::tr!(
                            en = "The dictation could not finish: {}",
                            fr = "La dictée n'a pas pu se terminer : {}",
                            m
                        )
                    });
                    return self.fail(message, vec![]);
                }
                written
            }
            None => return vec![],
        };
        if text.is_empty() {
            return match failure {
                Some(message) => self.fail(message, vec![]),
                None => {
                    self.phase = Phase::Hidden;
                    vec![Effect::Hide]
                }
            };
        }
        self.kept = true;
        let mut out = vec![Effect::Remember(text.clone())];
        if self.delivering {
            // La pilule est partie : le texte va à l'app (Wayland, Windows) ;
            // la panne du micro attend la réponse (`delivered`).
            self.mic_failure = failure;
            self.delivered = Some(text.clone());
            self.phase = Phase::Delivering;
            out.push(Effect::Deliver(text));
            return out;
        }
        if !self.clipboard_reachable {
            // Le texte attend « Copier » : la panne ne le chasse pas.
            self.phase = Phase::Holding(text);
            out.insert(0, Effect::Show);
            return out;
        }
        out.push(Effect::WriteClipboard(text));
        match failure {
            Some(failure) => self.fail(failed_but_copied(&failure), out),
            None => {
                out.insert(0, Effect::Show);
                out.extend(self.notice());
                out
            }
        }
    }

    /// La réponse du moyen de saisie : collé, rien à dire (sauf la panne du
    /// micro) ; copié, le message « Texte copié » ; rien d'écrit, la pilule
    /// garde le texte avec « Copier ». Hors de `Delivering`, sans effet.
    fn delivered(&mut self, d: Delivery) -> Vec<Effect> {
        if self.phase != Phase::Delivering {
            return vec![];
        }
        let failure = self.mic_failure.take();
        let text = self.delivered.take().unwrap_or_default();
        match (d, failure) {
            (Delivery::Pasted, None) => {
                self.phase = Phase::Hidden;
                vec![Effect::Hide]
            }
            (Delivery::Pasted, Some(failure)) => self.fail(failure, vec![]),
            (Delivery::Copied, None) => {
                let mut out = vec![Effect::Show];
                out.extend(self.notice());
                out
            }
            (Delivery::Copied, Some(failure)) => self.fail(failed_but_copied(&failure), vec![]),
            // Rien de collé, presse-papiers à portée (Windows) : copié,
            // comme sans moyen de saisie.
            (Delivery::Unreachable, failure) if self.clipboard_reachable => {
                let mut out = vec![Effect::WriteClipboard(text)];
                match failure {
                    Some(failure) => self.fail(failed_but_copied(&failure), out),
                    None => {
                        out.insert(0, Effect::Show);
                        out.extend(self.notice());
                        out
                    }
                }
            }
            // Le texte prime sur la panne, comme sans moyen de saisie.
            (Delivery::Unreachable, _) => {
                self.phase = Phase::Holding(text);
                vec![Effect::Show]
            }
        }
    }
}

/// La panne, et que le texte est copié : sans la seconde moitié, la dictée
/// semblerait perdue.
fn failed_but_copied(failure: &str) -> String {
    dysflow::tr!(en = "{}. {}", fr = "{}. {}", failure, copied())
}

/// « Texte copié : Ctrl+V pour le coller », le texte du Mac où ⌘V devient
/// Ctrl+V.
fn copied() -> &'static str {
    dysflow::tr!(
        "Text copied: press Ctrl+V to paste",
        "Texte copié : Ctrl+V pour le coller"
    )
}

#[cfg(test)]
mod trace_tests {
    use super::*;

    #[test]
    fn the_journal_never_carries_the_dictated_text() {
        let secret = "mon code est 1234";
        let lines = [
            Phase::Holding(secret.into()).trace(),
            Input::Finished(Ok(secret.into())).trace().unwrap(),
            Input::Engine(Event::Ended {
                text: secret.into(),
            })
            .trace()
            .unwrap(),
            Input::Hold(secret.into()).trace().unwrap(),
        ];
        for line in lines {
            assert!(!line.contains("1234"), "{line}");
        }
        assert_eq!(
            Input::Finished(Ok(secret.into())).trace().unwrap(),
            "texte final, 17 caractères"
        );
        let partial = Input::Engine(Event::Partial {
            committed: secret.into(),
            pending: String::new(),
        });
        assert_eq!(partial.trace(), None, "trop fréquent, et c'est du texte");
    }

    #[test]
    fn a_download_says_its_share() {
        let phase = Phase::Preparing {
            download: Some(0.426),
        };
        assert_eq!(phase.trace(), "téléchargement 43 %");
        assert_eq!(Input::Download(0.5).trace(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::i18n::{with_ui_lang, UiLang};

    fn timer_of(effects: &[Effect]) -> u64 {
        effects
            .iter()
            .find_map(|e| match e {
                Effect::After(_, n) => Some(*n),
                _ => None,
            })
            .expect("une minuterie")
    }

    fn partial(committed: &str, pending: &str) -> Input {
        Input::Engine(Event::Partial {
            committed: committed.into(),
            pending: pending.into(),
        })
    }

    /// Une dictée à l'écoute.
    fn listening(clipboard: bool) -> Flow {
        let mut f = Flow::new(clipboard);
        f.input(Input::Toggle);
        f.input(Input::Engine(Event::Ready));
        assert_eq!(f.phase(), &Phase::Listening);
        f
    }

    #[test]
    fn a_first_press_shows_the_pill_and_starts_the_engine() {
        let mut f = Flow::new(true);
        let out = f.input(Input::Toggle);
        assert_eq!(
            out,
            vec![Effect::Show, Effect::PauseReading, Effect::StartEngine]
        );
        assert_eq!(f.phase(), &Phase::Preparing { download: None });
    }

    #[test]
    fn a_second_press_while_loading_cancels_without_writing_anything() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        let out = f.input(Input::Toggle);
        assert_eq!(
            out,
            vec![Effect::StopMic, Effect::CancelEngine, Effect::Hide]
        );
        assert_eq!(f.phase(), &Phase::Hidden);
        assert!(!out
            .iter()
            .any(|e| matches!(e, Effect::WriteClipboard(_) | Effect::Remember(_))));
        // Un résultat qui arrive après coup n'écrit rien non plus.
        assert_eq!(f.input(Input::Finished(Ok("texte".into()))), vec![]);
        assert_eq!(f.phase(), &Phase::Hidden);
    }

    #[test]
    fn a_second_press_while_downloading_cancels_too() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        f.input(Input::ModelMissing);
        let out = f.input(Input::Toggle);
        assert_eq!(
            out,
            vec![Effect::StopMic, Effect::CancelEngine, Effect::Hide]
        );
        assert_eq!(f.phase(), &Phase::Hidden);
        assert_eq!(f.input(Input::Download(1.0)), vec![]);
    }

    #[test]
    fn the_second_press_while_listening_stops_and_closes() {
        let mut f = listening(true);
        let out = f.input(Input::Toggle);
        assert_eq!(out.len(), 4);
        assert_eq!(&out[..3], &[Effect::Hide, Effect::StopMic, Effect::Finish]);
        assert!(matches!(out[3], Effect::After(d, _) if d == CLOSING));
        assert_eq!(f.phase(), &Phase::Finishing);
        assert_eq!(f.input(Input::Toggle), vec![]);
        assert_eq!(f.phase(), &Phase::Finishing);
    }

    #[test]
    fn an_empty_dictation_leaves_the_clipboard_alone() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        f.input(Input::Engine(Event::Ready));
        let stop = f.input(Input::Toggle);
        let n = timer_of(&stop);
        f.input(Input::Finished(Ok("  ".into())));
        let end = f.input(Input::Timer(n));
        assert_eq!(end, vec![Effect::Hide]);
        assert_eq!(f.phase(), &Phase::Hidden);
    }

    #[test]
    fn where_the_clipboard_is_reachable_the_text_is_copied_and_said() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(true);
            let n = timer_of(&f.input(Input::Toggle));
            assert_eq!(f.input(Input::Finished(Ok("bonjour".into()))), vec![]);
            let end = f.input(Input::Timer(n));
            assert_eq!(end.len(), 4);
            assert_eq!(
                &end[..3],
                &[
                    Effect::Show,
                    Effect::Remember("bonjour".into()),
                    Effect::WriteClipboard("bonjour".into())
                ]
            );
            assert!(matches!(end[3], Effect::After(d, _) if d == NOTICE));
            assert_eq!(
                f.phase(),
                &Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
            );
            // La minuterie du message ferme la pilule.
            let m = timer_of(&end);
            assert_eq!(f.input(Input::Timer(m)), vec![Effect::Hide]);
            assert_eq!(f.phase(), &Phase::Hidden);
        });
    }

    #[test]
    fn on_wayland_the_text_waits_in_the_pill_until_copy() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(false);
            let n = timer_of(&f.input(Input::Toggle));
            f.input(Input::Finished(Ok("bonjour".into())));
            let end = f.input(Input::Timer(n));
            assert_eq!(end, vec![Effect::Show, Effect::Remember("bonjour".into())]);
            assert_eq!(f.phase(), &Phase::Holding("bonjour".into()));

            let copied = f.input(Input::Copied);
            assert_eq!(copied[0], Effect::Show);
            assert_eq!(copied[1], Effect::WriteClipboard("bonjour".into()));
            assert!(matches!(copied[2], Effect::After(d, _) if d == NOTICE));
            assert!(matches!(f.phase(), Phase::Notice(_)));
        });
    }

    /// Une dictée Wayland qui sait remettre son texte, à l'écoute.
    fn delivering_listening() -> Flow {
        let mut f = Flow::new(false).delivering();
        f.input(Input::Toggle);
        f.input(Input::Engine(Event::Ready));
        assert_eq!(f.phase(), &Phase::Listening);
        f
    }

    /// … jusqu'à la remise de « bonjour » (second appui, fin, fermeture).
    fn delivering_bonjour() -> (Flow, Vec<Effect>) {
        let mut f = delivering_listening();
        let n = timer_of(&f.input(Input::Toggle));
        assert_eq!(f.input(Input::Finished(Ok("bonjour".into()))), vec![]);
        let end = f.input(Input::Timer(n));
        (f, end)
    }

    #[test]
    fn a_delivering_flow_hands_the_text_to_the_deliverer_after_the_pill_closes() {
        let mut f = delivering_listening();
        let n = timer_of(&f.input(Input::Toggle));
        assert_eq!(
            f.input(Input::Finished(Ok("bonjour".into()))),
            vec![],
            "rien avant la fermeture de la pilule"
        );
        let end = f.input(Input::Timer(n));
        assert_eq!(
            end,
            vec![
                Effect::Remember("bonjour".into()),
                Effect::Deliver("bonjour".into())
            ]
        );
        assert_eq!(f.phase(), &Phase::Delivering);
    }

    #[test]
    fn a_pasted_delivery_ends_without_a_word() {
        let (mut f, _) = delivering_bonjour();
        assert_eq!(
            f.input(Input::Delivered(Delivery::Pasted)),
            vec![Effect::Hide]
        );
        assert_eq!(f.phase(), &Phase::Hidden);
        // Une seconde remise n'a plus d'effet.
        assert_eq!(f.input(Input::Delivered(Delivery::Pasted)), vec![]);
    }

    #[test]
    fn a_copied_delivery_says_the_text_is_copied() {
        with_ui_lang(UiLang::Fr, || {
            let (mut f, _) = delivering_bonjour();
            let out = f.input(Input::Delivered(Delivery::Copied));
            assert_eq!(out.len(), 2, "{out:?}");
            assert_eq!(out[0], Effect::Show);
            assert!(matches!(out[1], Effect::After(d, _) if d == NOTICE));
            assert_eq!(
                f.phase(),
                &Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
            );
            assert_eq!(f.input(Input::Timer(timer_of(&out))), vec![Effect::Hide]);
            assert_eq!(f.phase(), &Phase::Hidden);
        });
    }

    #[test]
    fn an_unreachable_delivery_keeps_the_text_in_the_pill() {
        with_ui_lang(UiLang::Fr, || {
            let (mut f, _) = delivering_bonjour();
            assert_eq!(
                f.input(Input::Delivered(Delivery::Unreachable)),
                vec![Effect::Show]
            );
            assert_eq!(f.phase(), &Phase::Holding("bonjour".into()));
            let copied = f.input(Input::Copied);
            assert_eq!(copied[0], Effect::Show);
            assert_eq!(copied[1], Effect::WriteClipboard("bonjour".into()));
            assert!(matches!(copied[2], Effect::After(d, _) if d == NOTICE));
            assert_eq!(
                f.phase(),
                &Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
            );
        });
    }

    #[test]
    fn toggles_and_cancels_while_delivering_change_nothing() {
        let (mut f, _) = delivering_bonjour();
        assert_eq!(f.input(Input::Toggle), vec![]);
        assert_eq!(f.phase(), &Phase::Delivering);
        assert_eq!(f.input(Input::Cancel), vec![]);
        assert_eq!(f.phase(), &Phase::Delivering);
        assert_eq!(f.input(Input::Hold("autre".into())), vec![]);
        assert_eq!(f.phase(), &Phase::Delivering);
        // La remise arrive toujours.
        assert_eq!(
            f.input(Input::Delivered(Delivery::Pasted)),
            vec![Effect::Hide]
        );
    }

    #[test]
    fn a_mic_failure_then_a_delivery_still_says_the_failure() {
        with_ui_lang(UiLang::Fr, || {
            let lost = || {
                let mut f = delivering_listening();
                let n = timer_of(&f.input(Input::MicFailed("Aucun micro branché".into())));
                f.input(Input::Finished(Ok("Bonjour".into())));
                let end = f.input(Input::Timer(n));
                assert_eq!(
                    end,
                    vec![
                        Effect::Remember("Bonjour".into()),
                        Effect::Deliver("Bonjour".into())
                    ]
                );
                assert_eq!(f.phase(), &Phase::Delivering);
                f
            };

            let mut f = lost();
            let out = f.input(Input::Delivered(Delivery::Copied));
            assert_eq!(out[0], Effect::Show);
            assert!(matches!(out[1], Effect::After(d, _) if d == FAILURE));
            assert_eq!(
                f.phase(),
                &Phase::Failed("Aucun micro branché. Texte copié : Ctrl+V pour le coller".into())
            );

            let mut f = lost();
            let out = f.input(Input::Delivered(Delivery::Pasted));
            assert_eq!(out[0], Effect::Show);
            assert!(matches!(out[1], Effect::After(d, _) if d == FAILURE));
            assert_eq!(f.phase(), &Phase::Failed("Aucun micro branché".into()));

            let mut f = lost();
            assert_eq!(
                f.input(Input::Delivered(Delivery::Unreachable)),
                vec![Effect::Show]
            );
            assert_eq!(f.phase(), &Phase::Holding("Bonjour".into()));

            // La dictée suivante n'hérite pas de la panne.
            f.input(Input::Toggle);
            f.input(Input::Engine(Event::Ready));
            let n = timer_of(&f.input(Input::Toggle));
            f.input(Input::Finished(Ok("b".into())));
            f.input(Input::Timer(n));
            assert_eq!(
                f.input(Input::Delivered(Delivery::Pasted)),
                vec![Effect::Hide]
            );
        });
    }

    #[test]
    fn without_delivering_wayland_keeps_the_copy_button() {
        let mut f = listening(false);
        let n = timer_of(&f.input(Input::Toggle));
        f.input(Input::Finished(Ok("bonjour".into())));
        let end = f.input(Input::Timer(n));
        assert_eq!(end, vec![Effect::Show, Effect::Remember("bonjour".into())]);
        assert_eq!(f.phase(), &Phase::Holding("bonjour".into()));
        assert_eq!(f.input(Input::Delivered(Delivery::Pasted)), vec![]);
        assert_eq!(f.phase(), &Phase::Holding("bonjour".into()));
    }

    /// Windows : le presse-papiers est à portée, et un moyen de saisie
    /// colle le texte. Il l'emporte : sans lui, le texte n'était que copié.
    #[test]
    fn with_a_deliverer_the_text_is_delivered_even_where_the_clipboard_is_reachable() {
        let mut f = Flow::new(true).delivering();
        f.input(Input::Toggle);
        f.input(Input::Engine(Event::Ready));
        let n = timer_of(&f.input(Input::Toggle));
        f.input(Input::Finished(Ok("bonjour".into())));
        let end = f.input(Input::Timer(n));
        assert_eq!(
            end,
            vec![
                Effect::Remember("bonjour".into()),
                Effect::Deliver("bonjour".into())
            ]
        );
        assert_eq!(f.phase(), &Phase::Delivering);
    }

    /// Windows, le collage impossible : le texte est copié et la pilule le
    /// dit, comme sans moyen de saisie (pas de « Copier » à cliquer).
    #[test]
    fn an_unreachable_delivery_copies_where_the_clipboard_is_reachable() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = Flow::new(true).delivering();
            f.input(Input::Toggle);
            f.input(Input::Engine(Event::Ready));
            let n = timer_of(&f.input(Input::Toggle));
            f.input(Input::Finished(Ok("bonjour".into())));
            f.input(Input::Timer(n));
            let out = f.input(Input::Delivered(Delivery::Unreachable));
            assert_eq!(out[0], Effect::Show);
            assert_eq!(out[1], Effect::WriteClipboard("bonjour".into()));
            assert!(matches!(out[2], Effect::After(d, _) if d == NOTICE));
            assert_eq!(
                f.phase(),
                &Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
            );
        });
    }

    #[test]
    fn a_press_while_holding_starts_a_new_dictation() {
        let mut f = listening(false);
        let n = timer_of(&f.input(Input::Toggle));
        f.input(Input::Finished(Ok("bonjour".into())));
        f.input(Input::Timer(n));
        let out = f.input(Input::Toggle);
        assert_eq!(
            out,
            vec![Effect::Show, Effect::PauseReading, Effect::StartEngine]
        );
        assert_eq!(f.phase(), &Phase::Preparing { download: None });
        assert_eq!(f.transcript().text(), "");
    }

    #[test]
    fn the_last_dictation_can_be_held_for_copy_outside_a_dictation() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = Flow::new(false);
            assert_eq!(f.input(Input::Hold("avant".into())), vec![Effect::Show]);
            assert_eq!(f.phase(), &Phase::Holding("avant".into()));
            let copied = f.input(Input::Copied);
            assert_eq!(copied[1], Effect::WriteClipboard("avant".into()));
            // La croix le ferme sans le retenir une seconde fois.
            let mut f = Flow::new(false);
            f.input(Input::Hold("avant".into()));
            assert_eq!(
                f.input(Input::Cancel),
                vec![Effect::StopMic, Effect::CancelEngine, Effect::Hide]
            );
            // Pendant une dictée, rien.
            let mut f = listening(false);
            assert_eq!(f.input(Input::Hold("avant".into())), vec![]);
            assert_eq!(f.phase(), &Phase::Listening);
        });
    }

    #[test]
    fn the_text_is_handed_over_only_after_the_pill_has_closed() {
        // Finished avant la minuterie.
        let mut f = listening(true);
        let n = timer_of(&f.input(Input::Toggle));
        assert_eq!(f.input(Input::Finished(Ok("un".into()))), vec![]);
        assert_eq!(f.phase(), &Phase::Finishing);
        let end = f.input(Input::Timer(n));
        assert_eq!(end[1], Effect::Remember("un".into()));
        assert_eq!(end[2], Effect::WriteClipboard("un".into()));

        // La minuterie avant Finished.
        let mut f = listening(true);
        let n = timer_of(&f.input(Input::Toggle));
        assert_eq!(f.input(Input::Timer(n)), vec![]);
        assert_eq!(f.phase(), &Phase::Finishing);
        let end = f.input(Input::Finished(Ok("deux".into())));
        assert_eq!(end[1], Effect::Remember("deux".into()));
        assert_eq!(end[2], Effect::WriteClipboard("deux".into()));
    }

    #[test]
    fn a_load_failure_is_shown_then_the_pill_leaves() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = Flow::new(true);
            f.input(Input::Toggle);
            let out = f.input(Input::Engine(Event::Failed("modèle absent".into())));
            assert_eq!(
                &out[..3],
                &[Effect::Show, Effect::StopMic, Effect::CancelEngine]
            );
            assert!(matches!(out[3], Effect::After(d, _) if d == FAILURE));
            assert_eq!(
                f.phase(),
                &Phase::Failed("La dictée n'a pas pu démarrer : modèle absent".into())
            );
            let n = timer_of(&out);
            assert_eq!(f.input(Input::Timer(n)), vec![Effect::Hide]);
            assert_eq!(f.phase(), &Phase::Hidden);
        });
    }

    #[test]
    fn a_failure_after_ready_does_not_stop_the_dictation() {
        let mut f = listening(true);
        let out = f.input(Input::Engine(Event::Failed("énoncé illisible".into())));
        assert_eq!(out, vec![]);
        assert_eq!(f.phase(), &Phase::Listening);
    }

    #[test]
    fn a_timer_from_an_earlier_dictation_is_ignored() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        let out = f.input(Input::Engine(Event::Failed("x".into())));
        let old = timer_of(&out);
        // Une nouvelle dictée démarre avant la minuterie de l'échec.
        f.input(Input::Toggle);
        f.input(Input::Engine(Event::Ready));
        assert_eq!(f.input(Input::Timer(old)), vec![]);
        assert_eq!(f.phase(), &Phase::Listening);
        // Et un message en cours n'est pas fermé par une vieille minuterie.
        let mut f = listening(true);
        let n = timer_of(&f.input(Input::Toggle));
        f.input(Input::Finished(Ok("a".into())));
        let notice = f.input(Input::Timer(n));
        let m = timer_of(&notice);
        assert_eq!(f.input(Input::Timer(m + 100)), vec![]);
        assert!(matches!(f.phase(), Phase::Notice(_)));
    }

    #[test]
    fn a_missing_model_downloads_then_starts_listening() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        assert_eq!(f.input(Input::ModelMissing), vec![Effect::Download]);
        assert_eq!(
            f.phase(),
            &Phase::Preparing {
                download: Some(0.0)
            }
        );
        assert_eq!(f.input(Input::Download(0.42)), vec![]);
        assert_eq!(
            f.phase(),
            &Phase::Preparing {
                download: Some(0.42)
            }
        );
        assert_eq!(f.input(Input::Download(1.0)), vec![Effect::StartEngine]);
        assert_eq!(f.phase(), &Phase::Preparing { download: None });
        f.input(Input::Engine(Event::Ready));
        assert_eq!(f.phase(), &Phase::Listening);
    }

    #[test]
    fn a_failed_download_is_shown_like_a_load_failure() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = Flow::new(true);
            f.input(Input::Toggle);
            f.input(Input::ModelMissing);
            let out = f.input(Input::DownloadFailed("réseau coupé".into()));
            assert_eq!(
                &out[..3],
                &[Effect::Show, Effect::StopMic, Effect::CancelEngine]
            );
            assert!(matches!(out[3], Effect::After(d, _) if d == FAILURE));
            assert_eq!(
                f.phase(),
                &Phase::Failed("Le modèle de dictée n'a pas pu s'installer : réseau coupé".into())
            );
            assert_eq!(f.input(Input::Timer(timer_of(&out))), vec![Effect::Hide]);
            assert_eq!(f.phase(), &Phase::Hidden);
            with_ui_lang(UiLang::En, || {
                let mut f = Flow::new(true);
                f.input(Input::Toggle);
                f.input(Input::ModelMissing);
                f.input(Input::DownloadFailed("network down".into()));
                assert_eq!(
                    f.phase(),
                    &Phase::Failed(
                        "The dictation model could not be installed: network down".into()
                    )
                );
            });
        });
    }

    #[test]
    fn cancel_remembers_what_was_said() {
        let mut f = listening(true);
        f.input(partial("Bonjour", "tout le"));
        assert_eq!(f.transcript().text(), "Bonjour tout le");
        let out = f.input(Input::Cancel);
        assert_eq!(
            out,
            vec![
                Effect::Remember("Bonjour tout le".into()),
                Effect::StopMic,
                Effect::CancelEngine,
                Effect::Hide
            ]
        );
        assert_eq!(f.phase(), &Phase::Hidden);
        assert_eq!(f.input(Input::Cancel), vec![]);
    }

    #[test]
    fn cancel_without_words_remembers_nothing() {
        let mut f = listening(true);
        let out = f.input(Input::Cancel);
        assert_eq!(
            out,
            vec![Effect::StopMic, Effect::CancelEngine, Effect::Hide]
        );
    }

    /// Ruling 16 (I4, remplace Ruling 10 à l'écoute) : un micro perdu en
    /// pleine écoute finit la dictée comme un second appui ; le texte rendu
    /// est retenu et copié, puis la panne se montre.
    #[test]
    fn a_lost_microphone_while_listening_finishes_and_keeps_the_text() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(true);
            f.input(partial("Bonjour", ""));
            let out = f.input(Input::MicFailed("Aucun micro branché".into()));
            assert_eq!(&out[..3], &[Effect::Hide, Effect::StopMic, Effect::Finish]);
            assert!(matches!(out[3], Effect::After(d, _) if d == CLOSING));
            assert_eq!(out.len(), 4);
            assert_eq!(f.phase(), &Phase::Finishing);
            let n = timer_of(&out);
            assert_eq!(f.input(Input::Finished(Ok("Bonjour tout".into()))), vec![]);
            let end = f.input(Input::Timer(n));
            assert_eq!(
                &end[..3],
                &[
                    Effect::Show,
                    Effect::Remember("Bonjour tout".into()),
                    Effect::WriteClipboard("Bonjour tout".into())
                ]
            );
            assert!(matches!(end[3], Effect::After(d, _) if d == FAILURE));
            // La panne et le texte copié, dans un seul message (tour 2).
            assert_eq!(
                f.phase(),
                &Phase::Failed("Aucun micro branché. Texte copié : Ctrl+V pour le coller".into())
            );
            // Fermer ensuite ne le retient pas une seconde fois.
            assert_eq!(
                f.input(Input::Cancel),
                vec![Effect::StopMic, Effect::CancelEngine, Effect::Hide]
            );
        });
    }

    #[test]
    fn a_lost_microphone_with_text_says_it_was_copied_in_english_too() {
        with_ui_lang(UiLang::En, || {
            let mut f = listening(true);
            let n = timer_of(&f.input(Input::MicFailed("No microphone connected".into())));
            f.input(Input::Finished(Ok("Hello".into())));
            f.input(Input::Timer(n));
            assert_eq!(
                f.phase(),
                &Phase::Failed(
                    "No microphone connected. Text copied: press Ctrl+V to paste".into()
                )
            );
        });
    }

    /// Le texte écrit rendu après une fin en échec est rogné comme celui
    /// d'une fin réussie ; des espaces seules ne sont pas du texte.
    #[test]
    fn a_failed_ending_with_only_spaces_written_has_no_text() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(true);
            f.input(partial("  ", " "));
            let n = timer_of(&f.input(Input::Toggle));
            f.input(Input::Finished(Err("x".into())));
            let end = f.input(Input::Timer(n));
            assert_eq!(end.len(), 2, "rien de retenu ni de copié : {end:?}");
            assert_eq!(
                f.phase(),
                &Phase::Failed("La dictée n'a pas pu se terminer : x".into())
            );
        });
    }

    #[test]
    fn a_lost_microphone_with_nothing_said_shows_the_failure() {
        let mut f = listening(true);
        let n = timer_of(&f.input(Input::MicFailed("Aucun micro branché".into())));
        f.input(Input::Finished(Ok(" ".into())));
        let end = f.input(Input::Timer(n));
        assert_eq!(end[0], Effect::Show);
        assert!(matches!(end[1], Effect::After(d, _) if d == FAILURE));
        assert_eq!(end.len(), 2, "rien de retenu ni de copié");
        assert_eq!(f.phase(), &Phase::Failed("Aucun micro branché".into()));
    }

    #[test]
    fn on_wayland_a_lost_microphone_keeps_the_text_for_copy() {
        let mut f = listening(false);
        let n = timer_of(&f.input(Input::MicFailed("Aucun micro branché".into())));
        f.input(Input::Finished(Ok("Bonjour".into())));
        let end = f.input(Input::Timer(n));
        assert_eq!(end, vec![Effect::Show, Effect::Remember("Bonjour".into())]);
        assert_eq!(f.phase(), &Phase::Holding("Bonjour".into()));
    }

    #[test]
    fn a_lost_microphone_while_preparing_cancels() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        let out = f.input(Input::MicFailed("Aucun micro branché".into()));
        assert_eq!(&out[..2], &[Effect::Show, Effect::CancelEngine]);
        assert!(matches!(out[2], Effect::After(d, _) if d == FAILURE));
        assert_eq!(f.phase(), &Phase::Failed("Aucun micro branché".into()));
    }

    #[test]
    fn the_next_dictation_does_not_inherit_a_microphone_failure() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(true);
            let n = timer_of(&f.input(Input::MicFailed("Aucun micro branché".into())));
            f.input(Input::Finished(Ok("a".into())));
            f.input(Input::Timer(n));
            f.input(Input::Toggle);
            f.input(Input::Engine(Event::Ready));
            let n = timer_of(&f.input(Input::Toggle));
            f.input(Input::Finished(Ok("b".into())));
            f.input(Input::Timer(n));
            assert_eq!(
                f.phase(),
                &Phase::Notice("Texte copié : Ctrl+V pour le coller".into())
            );
        });
    }

    #[test]
    fn a_lost_microphone_after_the_second_press_keeps_the_text() {
        let mut f = listening(true);
        f.input(partial("Bonjour", ""));
        let n = timer_of(&f.input(Input::Toggle));
        assert_eq!(f.input(Input::MicFailed("débranché".into())), vec![]);
        assert_eq!(f.phase(), &Phase::Finishing);
        assert_eq!(f.input(Input::Finished(Ok("Bonjour".into()))), vec![]);
        let end = f.input(Input::Timer(n));
        assert_eq!(end[1], Effect::Remember("Bonjour".into()));
        assert_eq!(end[2], Effect::WriteClipboard("Bonjour".into()));
    }

    #[test]
    fn the_pill_visibility_is_said_by_effects_in_order() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(true);
            let stop = f.input(Input::Toggle);
            assert_eq!(stop[0], Effect::Hide);
            let n = timer_of(&stop);
            f.input(Input::Finished(Ok("a".into())));
            let end = f.input(Input::Timer(n));
            assert_eq!(end[0], Effect::Show);
            assert!(matches!(end.last(), Some(Effect::After(d, _)) if *d == NOTICE));
        });
    }

    /// Ruling 16 (I1) : une fin en échec sans texte dit que la dictée n'a
    /// pas pu se terminer, sans rien retenir ; après la fermeture de la
    /// pilule, et avant.
    #[test]
    fn a_failed_ending_without_text_is_shown() {
        with_ui_lang(UiLang::Fr, || {
            let mut f = listening(true);
            let n = timer_of(&f.input(Input::Toggle));
            f.input(Input::Timer(n));
            let out = f.input(Input::Finished(Err("lecture ratée".into())));
            assert_eq!(out[0], Effect::Show);
            assert!(matches!(out[1], Effect::After(d, _) if d == FAILURE));
            assert_eq!(out.len(), 2, "rien de retenu ni de copié");
            assert_eq!(
                f.phase(),
                &Phase::Failed("La dictée n'a pas pu se terminer : lecture ratée".into())
            );
            assert_eq!(f.input(Input::Timer(timer_of(&out))), vec![Effect::Hide]);
        });
        with_ui_lang(UiLang::En, || {
            let mut f = listening(true);
            let n = timer_of(&f.input(Input::Toggle));
            assert_eq!(f.input(Input::Finished(Err("bad read".into()))), vec![]);
            let out = f.input(Input::Timer(n));
            assert_eq!(out.len(), 2);
            assert_eq!(
                f.phase(),
                &Phase::Failed("The dictation could not finish: bad read".into())
            );
        });
    }

    /// Ruling 16 (I1) : une fin en échec garde le texte déjà écrit, rendu
    /// comme une fin réussie ; avant et après la fermeture de la pilule.
    #[test]
    fn a_failed_ending_keeps_the_text_already_written() {
        for finished_first in [true, false] {
            let mut f = listening(true);
            f.input(partial("Bonjour", "tout le monde"));
            let n = timer_of(&f.input(Input::Toggle));
            let end = if finished_first {
                assert_eq!(f.input(Input::Finished(Err("x".into()))), vec![]);
                f.input(Input::Timer(n))
            } else {
                assert_eq!(f.input(Input::Timer(n)), vec![]);
                f.input(Input::Finished(Err("x".into())))
            };
            assert_eq!(
                &end[..3],
                &[
                    Effect::Show,
                    Effect::Remember("Bonjour tout le monde".into()),
                    Effect::WriteClipboard("Bonjour tout le monde".into())
                ],
                "Finished avant la minuterie : {finished_first}"
            );
            assert!(matches!(end[3], Effect::After(d, _) if d == NOTICE));
            assert!(matches!(f.phase(), Phase::Notice(_)));
        }
        // Sous Wayland, le texte attend dans la pilule.
        let mut f = listening(false);
        f.input(partial("Bonjour", ""));
        let n = timer_of(&f.input(Input::Toggle));
        f.input(Input::Finished(Err("x".into())));
        let end = f.input(Input::Timer(n));
        assert_eq!(end, vec![Effect::Show, Effect::Remember("Bonjour".into())]);
        assert_eq!(f.phase(), &Phase::Holding("Bonjour".into()));
    }

    #[test]
    fn the_engine_events_fill_the_text_and_the_figures() {
        let mut f = Flow::new(true);
        f.input(Input::Toggle);
        f.input(Input::Engine(Event::Loading));
        assert!(f.loading());
        f.input(Input::Engine(Event::Loaded(Duration::from_millis(900))));
        assert!(!f.loading());
        f.input(Input::Engine(Event::Ready));
        f.input(partial("Un deux", " trois "));
        f.input(Input::Engine(Event::Committed {
            text: "Un deux".into(),
            delay: Duration::from_millis(250),
        }));
        f.input(Input::Engine(Event::Memory(1234)));
        assert_eq!(f.load_time(), Some(Duration::from_millis(900)));
        assert_eq!(f.latency(), Some(Duration::from_millis(250)));
        assert_eq!(f.memory(), Some(1234));
        assert_eq!(f.transcript().text(), "Un deux trois");
        assert_eq!(f.transcript().committed, "Un deux");
    }
}
