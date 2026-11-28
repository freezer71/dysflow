//! Le moteur de dictée de l'app, derrière un trait : le contrôleur et la
//! pilule ne connaissent que `DictationEngine` et `Running`. `CoreEngine`
//! est Parakeet v3 int8 du cœur (`dysflow::stt`), gardé chargé d'une dictée
//! à l'autre ; `FakeEngine` est la doublure publique des tests (les essais
//! d'intégration des tâches suivantes).

use dysflow::stt::dictation::Event;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

/// Le paquet du catalogue que dicte l'app de bureau.
pub const MODEL_ID: &str = "parakeet_tdt_v3_int8";

/// L'état du modèle de dictée sur cette machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelState {
    /// Ce binaire ne sait pas dicter (construit sans la feature `dictation`).
    Unsupported,
    /// Le modèle n'est pas installé : à télécharger.
    Missing,
    /// Le modèle est installé.
    Installed,
}

/// Un moteur de dictée : sait dire où en est son modèle, et lancer une dictée.
pub trait DictationEngine: Send + Sync {
    fn state(&self) -> ModelState;
    /// Lance une dictée. **Peut bloquer** (premier `recognizer_for`, chargement
    /// de Silero dans `detector_for`) : à appeler hors du fil de l'interface.
    /// `sink` reçoit les événements sur le fil de la
    /// dictée, jamais après `cancel`, et ne doit pas rappeler la dictée.
    fn start(&self, sink: Box<dyn Fn(Event) + Send>) -> Result<Box<dyn Running>, String>;
    /// Le temps de garde du modèle chargé (`keep_voice_minutes` : négatif,
    /// jamais libéré ; 0, aussitôt) : s'applique au modèle déjà gardé et à
    /// celui qu'on créera ensuite.
    fn set_keep_minutes(&self, minutes: i64);
}

/// Une dictée en cours.
pub trait Running: Send + Sync {
    fn push(&self, samples: &[f32]);
    /// Fin de la parole : rend tout le texte. **Bloque** jusqu'à la dernière
    /// lecture (des secondes) : jamais sur le fil de l'interface.
    fn finish(&self) -> Result<String, String>;
    fn cancel(&self);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(feature = "dictation")]
type Kept = dysflow::stt::holder::Holder<Arc<dyn dysflow::stt::recognizer::Recognizer>>;

/// Parakeet v3 int8 par le cœur. Le reconnaisseur est créé au premier
/// `start` et gardé dans un `Holder` : les dictées suivantes ne rechargent
/// pas le modèle avant le délai de `set_keep_minutes`. Sans la feature
/// `dictation`, `state()` dit `Unsupported` et `start` refuse.
///
/// `ORT_DISABLE_TELEMETRY=1` est déjà posé au début de `run`
/// (`app/src/lib.rs`), avant tout chargement d'ONNX Runtime.
pub struct CoreEngine {
    keep_minutes: Mutex<i64>,
    #[cfg(feature = "dictation")]
    kept: Mutex<Option<Arc<Kept>>>,
}

impl CoreEngine {
    pub fn new(keep_minutes: i64) -> Self {
        Self {
            keep_minutes: Mutex::new(keep_minutes),
            #[cfg(feature = "dictation")]
            kept: Mutex::new(None),
        }
    }
}

/// Le dossier d'un paquet installé : le parent du fichier de `install_path`.
#[cfg(feature = "dictation")]
fn installed_directory(package: &dysflow::models::ModelPackage) -> Option<std::path::PathBuf> {
    dysflow::models::is_installed(package)
        .then(|| dysflow::models::install_path(package))
        .flatten()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
}

#[cfg(feature = "dictation")]
fn package() -> Option<&'static dysflow::models::ModelPackage> {
    dysflow::models::CATALOG.iter().find(|p| p.id == MODEL_ID)
}

impl DictationEngine for CoreEngine {
    fn state(&self) -> ModelState {
        #[cfg(feature = "dictation")]
        {
            match package() {
                Some(p) if dysflow::models::is_installed(p) => ModelState::Installed,
                _ => ModelState::Missing,
            }
        }
        #[cfg(not(feature = "dictation"))]
        {
            ModelState::Unsupported
        }
    }

    fn start(&self, sink: Box<dyn Fn(Event) + Send>) -> Result<Box<dyn Running>, String> {
        #[cfg(feature = "dictation")]
        {
            use dysflow::stt::dictation::{Dictation, Engine};
            use dysflow::stt::holder::{idle_delay, Holder};
            let package = package().ok_or_else(|| format!("{MODEL_ID}: unknown model"))?;
            let dir = installed_directory(package).ok_or_else(|| {
                dysflow::tr!(
                    "the dictation model isn't installed",
                    "le modèle de dictée n'est pas installé"
                )
                .to_string()
            })?;
            let holder = {
                let mut kept = lock(&self.kept);
                match kept.as_ref() {
                    Some(holder) => holder.clone(),
                    None => {
                        let threads = std::thread::available_parallelism()
                            .map_or(4, |n| n.get().min(8) as u32);
                        let recognizer = dysflow::stt::recognizer_for(package, threads)
                            .map_err(|e| e.to_string())?;
                        let holder = Arc::new(Holder::new(
                            recognizer,
                            idle_delay(*lock(&self.keep_minutes)),
                        ));
                        *kept = Some(holder.clone());
                        holder
                    }
                }
            };
            let detector = dysflow::stt::detector_for(package).map_err(|e| e.to_string())?;
            let dictation = Dictation::start(
                Engine::Segmented(holder, detector),
                &dir,
                "auto",
                move |event| sink(event),
            );
            Ok(Box::new(CoreRunning(dictation)))
        }
        #[cfg(not(feature = "dictation"))]
        {
            let _ = sink;
            Err(dysflow::tr!(
                "dictation isn't available in this build",
                "la dictée n'est pas disponible dans cette version"
            )
            .to_string())
        }
    }

    fn set_keep_minutes(&self, minutes: i64) {
        *lock(&self.keep_minutes) = minutes;
        #[cfg(feature = "dictation")]
        if let Some(holder) = lock(&self.kept).as_ref() {
            holder.set_release_after(dysflow::stt::holder::idle_delay(minutes));
        }
    }
}

#[cfg(feature = "dictation")]
struct CoreRunning(dysflow::stt::dictation::Dictation);

#[cfg(feature = "dictation")]
impl Running for CoreRunning {
    fn push(&self, samples: &[f32]) {
        self.0.push(samples);
    }
    fn finish(&self) -> Result<String, String> {
        self.0.finish().map_err(|e| e.to_string())
    }
    fn cancel(&self) {
        self.0.cancel();
    }
}

/// La doublure publique du moteur : rejoue des événements écrits d'avance.
/// Compte les échantillons reçus (`pushed`) et les annulations (`cancels`),
/// toutes dictées confondues.
pub struct FakeEngine {
    state: Mutex<ModelState>,
    script: Mutex<(Vec<Event>, String)>,
    keep_minutes: Mutex<Option<i64>>,
    pushed: Arc<AtomicUsize>,
    cancels: Arc<AtomicUsize>,
}

impl FakeEngine {
    pub fn new(state: ModelState) -> Self {
        Self {
            state: Mutex::new(state),
            script: Mutex::new((Vec::new(), String::new())),
            keep_minutes: Mutex::new(None),
            pushed: Arc::new(AtomicUsize::new(0)),
            cancels: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Les événements que rejouera chaque `start`, et le texte de `finish`.
    pub fn script(&self, events: Vec<Event>, final_text: &str) {
        *lock(&self.script) = (events, final_text.to_string());
    }

    pub fn set_state(&self, state: ModelState) {
        *lock(&self.state) = state;
    }

    /// Le nombre d'appels à `cancel`.
    pub fn cancels(&self) -> usize {
        self.cancels.load(Ordering::SeqCst)
    }

    /// Le nombre d'échantillons reçus par `push`.
    pub fn pushed(&self) -> usize {
        self.pushed.load(Ordering::SeqCst)
    }

    /// La dernière valeur reçue par `set_keep_minutes`.
    pub fn keep_minutes(&self) -> Option<i64> {
        *lock(&self.keep_minutes)
    }
}

impl DictationEngine for FakeEngine {
    fn state(&self) -> ModelState {
        *lock(&self.state)
    }

    fn start(&self, sink: Box<dyn Fn(Event) + Send>) -> Result<Box<dyn Running>, String> {
        let (events, text) = lock(&self.script).clone();
        let sink: SharedSink = Arc::new(Mutex::new(Some(sink)));
        let replay_sink = sink.clone();
        let replay = std::thread::spawn(move || {
            for event in events {
                // Le verrou est tenu pendant l'appel : `cancel` vide le sink
                // sous le même verrou, donc rien n'arrive après son retour.
                match lock(&replay_sink).as_ref() {
                    Some(sink) => sink(event),
                    None => break,
                }
            }
        });
        Ok(Box::new(FakeRunning {
            text,
            replay: Mutex::new(Some(replay)),
            sink,
            cancelled: std::sync::atomic::AtomicBool::new(false),
            pushed: self.pushed.clone(),
            cancels: self.cancels.clone(),
        }))
    }

    fn set_keep_minutes(&self, minutes: i64) {
        *lock(&self.keep_minutes) = Some(minutes);
    }
}

struct FakeRunning {
    text: String,
    replay: Mutex<Option<JoinHandle<()>>>,
    sink: SharedSink,
    cancelled: std::sync::atomic::AtomicBool,
    pushed: Arc<AtomicUsize>,
    cancels: Arc<AtomicUsize>,
}

type SharedSink = Arc<Mutex<Option<Box<dyn Fn(Event) + Send>>>>;

impl Running for FakeRunning {
    fn push(&self, samples: &[f32]) {
        self.pushed.fetch_add(samples.len(), Ordering::SeqCst);
    }

    /// Attend la fin du rejeu, comme le vrai `finish` lit tout avant de rendre.
    fn finish(&self) -> Result<String, String> {
        if let Some(replay) = lock(&self.replay).take() {
            let _ = replay.join();
        }
        if self.cancelled.load(Ordering::SeqCst) {
            // Comme `Dictation::finish` après `cancel`.
            return Err(dysflow::tr!("dictation cancelled", "dictée annulée").to_string());
        }
        Ok(self.text.clone())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        *lock(&self.sink) = None;
        self.cancels.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn without_the_engine_feature_dictation_is_unsupported() {
        if !cfg!(feature = "dictation") {
            let engine = CoreEngine::new(10);
            assert_eq!(engine.state(), ModelState::Unsupported);
            assert!(engine.start(Box::new(|_| {})).is_err());
        }
    }

    #[test]
    fn a_missing_model_is_missing_not_an_error() {
        // Racine de test vide (feature `test-paths`) : rien d'installé.
        if cfg!(feature = "dictation") {
            let engine = CoreEngine::new(10);
            assert_eq!(engine.state(), ModelState::Missing);
            assert!(engine.start(Box::new(|_| {})).is_err());
        }
    }

    #[test]
    fn the_fake_engine_replays_its_script_then_finishes() {
        let fake = FakeEngine::new(ModelState::Installed);
        fake.script(
            vec![
                Event::Ready,
                Event::Partial {
                    committed: "Bon".into(),
                    pending: "jour".into(),
                },
            ],
            "Bonjour",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let running = fake
            .start(Box::new(move |e| {
                let _ = tx.send(e);
            }))
            .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Ready
        );
        assert_eq!(running.finish().unwrap(), "Bonjour");
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Event::Partial { .. }
        ));
    }

    #[test]
    fn the_fake_engine_counts_pushed_samples_and_cancels() {
        let fake = FakeEngine::new(ModelState::Installed);
        let running = fake.start(Box::new(|_| {})).unwrap();
        running.push(&[0.0; 160]);
        running.push(&[0.0; 40]);
        running.cancel();
        assert_eq!((fake.pushed(), fake.cancels()), (200, 1));
        fake.set_keep_minutes(3);
        assert_eq!(fake.keep_minutes(), Some(3));
    }

    #[test]
    fn finishing_a_cancelled_fake_dictation_fails_like_the_core() {
        let fake = FakeEngine::new(ModelState::Installed);
        fake.script(vec![Event::Ready], "Bonjour");
        let running = fake.start(Box::new(|_| {})).unwrap();
        running.cancel();
        assert!(running.finish().is_err());
    }

    #[test]
    fn no_event_arrives_after_cancel_returns() {
        for _ in 0..50 {
            let fake = FakeEngine::new(ModelState::Installed);
            fake.script(vec![Event::Ready; 200], "x");
            let count = Arc::new(AtomicUsize::new(0));
            let seen = count.clone();
            let running = fake
                .start(Box::new(move |_| {
                    seen.fetch_add(1, Ordering::SeqCst);
                }))
                .unwrap();
            running.cancel();
            let after = count.load(Ordering::SeqCst);
            let _ = running.finish();
            std::thread::sleep(Duration::from_millis(1));
            assert_eq!(count.load(Ordering::SeqCst), after);
        }
    }
}
