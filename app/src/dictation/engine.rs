//! Le moteur de dictée de l'app, derrière un trait : le contrôleur et la
//! pilule ne connaissent que `DictationEngine` et `Running`. `CoreEngine`
//! est le modèle de dictée choisi (`[app] dictation_model`, Parakeet v3
//! int8 par défaut) du cœur (`dysflow::stt`), gardé chargé d'une dictée à
//! l'autre ; `FakeEngine` est la doublure publique des tests (les essais
//! d'intégration des tâches suivantes).

use dysflow::config::AppConfig;
use dysflow::models::{Kind, ModelPackage};
use dysflow::stt::dictation::Event;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

/// Le paquet du catalogue que dicte l'app de bureau quand rien d'autre
/// n'est choisi (le recommandé).
pub const MODEL_ID: &str = "parakeet_tdt_v3_int8";

/// Le modèle de dictée que la config choisit : `dictation_model` s'il est
/// une dictée que ce système calcule (le processeur, `OrtCpu`), sinon
/// Parakeet v3 int8 (une config d'avant le choix, un identifiant inconnu,
/// une voix de lecture, une dictée MLX du Mac).
pub fn chosen_dictation(config: &AppConfig) -> &'static ModelPackage {
    dictation_package(&config.dictation_model)
}

/// La dictée d'identifiant `id`, comme `chosen_dictation`.
pub fn dictation_package(id: &str) -> &'static ModelPackage {
    let cpu = dysflow::models::dictation_for(&[dysflow::compute::Accelerator::OrtCpu]);
    cpu.iter()
        .find(|p| p.id == id && p.kind == Kind::Dictation)
        .or_else(|| cpu.iter().find(|p| p.id == MODEL_ID))
        .copied()
        .expect("Parakeet v3 int8 est au catalogue du processeur")
}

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
    /// Le modèle choisi (`chosen_dictation` : un inconnu revient à
    /// Parakeet). La dictée en cours garde le sien ; la suivante prend
    /// celui-ci.
    fn set_model(&self, id: &str);
    /// L'identifiant du modèle choisi : celui que `state` décrit et que la
    /// prochaine dictée chargera.
    fn model_id(&self) -> &'static str;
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

type Kept = dysflow::stt::holder::Holder<Arc<dyn dysflow::stt::recognizer::Recognizer>>;

/// Le modèle choisi par le cœur. Le reconnaisseur est créé au premier
/// `start` et gardé dans un `Holder` : les dictées suivantes ne rechargent
/// pas le modèle avant le délai de `set_keep_minutes`. Un autre choix
/// (`set_model`) lâche le gardé ; la dictée en cours tient encore le sien.
/// Sans la feature `dictation`, `state()` dit `Unsupported` et `start`
/// refuse.
///
/// `ORT_DISABLE_TELEMETRY=1` est déjà posé au début de `run`
/// (`app/src/lib.rs`), avant tout chargement d'ONNX Runtime.
pub struct CoreEngine {
    keep_minutes: Mutex<i64>,
    /// Le modèle choisi. Son verrou n'est jamais tenu pendant un
    /// chargement : `state` et `set_model` ne bloquent pas l'interface.
    model: Mutex<&'static ModelPackage>,
    /// Le modèle gardé, avec l'identifiant de son paquet.
    kept: Mutex<Option<(&'static str, Arc<Kept>)>>,
}

impl CoreEngine {
    /// Parakeet v3 int8 jusqu'au premier `set_model`.
    pub fn new(keep_minutes: i64) -> Self {
        Self {
            keep_minutes: Mutex::new(keep_minutes),
            model: Mutex::new(dictation_package(MODEL_ID)),
            kept: Mutex::new(None),
        }
    }

    /// Le modèle gardé de `id`, s'il l'est.
    #[cfg_attr(not(feature = "dictation"), allow(dead_code))]
    fn kept_for(&self, id: &str) -> Option<Arc<Kept>> {
        lock(&self.kept)
            .as_ref()
            .filter(|(kept, _)| *kept == id)
            .map(|(_, holder)| holder.clone())
    }

    /// Garde `holder` pour `id`, si `id` est toujours le choix : un
    /// `set_model` arrivé pendant le chargement l'emporte.
    #[cfg_attr(not(feature = "dictation"), allow(dead_code))]
    fn keep(&self, id: &'static str, holder: Arc<Kept>) {
        let mut kept = lock(&self.kept);
        if lock(&self.model).id == id {
            *kept = Some((id, holder));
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

impl DictationEngine for CoreEngine {
    fn state(&self) -> ModelState {
        #[cfg(feature = "dictation")]
        {
            if dysflow::models::is_installed(*lock(&self.model)) {
                ModelState::Installed
            } else {
                ModelState::Missing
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
            // Le modèle de cette dictée : un `set_model` qui suit ne la
            // change plus (elle tient son `Holder`).
            let package = *lock(&self.model);
            let dir = installed_directory(package).ok_or_else(|| {
                dysflow::tr!(
                    "the dictation model isn't installed",
                    "le modèle de dictée n'est pas installé"
                )
                .to_string()
            })?;
            let holder = match self.kept_for(package.id) {
                Some(holder) => holder,
                None => {
                    let threads =
                        std::thread::available_parallelism().map_or(4, |n| n.get().min(8) as u32);
                    let recognizer = dysflow::stt::recognizer_for(package, threads)
                        .map_err(|e| e.to_string())?;
                    let holder = Arc::new(Holder::new(
                        recognizer,
                        idle_delay(*lock(&self.keep_minutes)),
                    ));
                    self.keep(package.id, holder.clone());
                    holder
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
        if let Some((_, holder)) = lock(&self.kept).as_ref() {
            holder.set_release_after(dysflow::stt::holder::idle_delay(minutes));
        }
    }

    fn set_model(&self, id: &str) {
        let package = dictation_package(id);
        {
            let mut model = lock(&self.model);
            if model.id == package.id {
                return;
            }
            *model = package;
        }
        // Lâché ici, le modèle se libère quand la dictée qui le tient finit.
        let dropped = lock(&self.kept).take();
        drop(dropped);
    }

    fn model_id(&self) -> &'static str {
        lock(&self.model).id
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
    model: Mutex<&'static str>,
    pushed: Arc<AtomicUsize>,
    cancels: Arc<AtomicUsize>,
}

impl FakeEngine {
    pub fn new(state: ModelState) -> Self {
        Self {
            state: Mutex::new(state),
            script: Mutex::new((Vec::new(), String::new())),
            keep_minutes: Mutex::new(None),
            model: Mutex::new(MODEL_ID),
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

    fn set_model(&self, id: &str) {
        *lock(&self.model) = dictation_package(id).id;
    }

    fn model_id(&self) -> &'static str {
        *lock(&self.model)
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
    fn an_old_config_dictates_with_parakeet() {
        // Un `config.toml` d'avant le choix : la clé manque.
        let dir = std::env::temp_dir().join(format!("dysflow-app-modele-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[app]\ninput_device = \"USB\"\n").unwrap();
        let config = dysflow::config::Config::read_from(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(config.app.dictation_model, "");
        assert_eq!(chosen_dictation(&config.app).id, "parakeet_tdt_v3_int8");
        assert_eq!(MODEL_ID, "parakeet_tdt_v3_int8");
    }

    #[test]
    fn an_unknown_or_speech_choice_falls_back_to_parakeet() {
        let chosen = |id: &str| {
            let config = AppConfig {
                dictation_model: id.into(),
                ..AppConfig::default()
            };
            chosen_dictation(&config).id
        };
        // Inconnu, une voix de lecture, une dictée MLX du Mac : Parakeet.
        for id in ["", "inconnu", "kokoro_82m_int8", "parakeet_tdt_v3"] {
            assert_eq!(chosen(id), MODEL_ID, "{id}");
        }
        // Les dictées du processeur se choisissent.
        for id in [
            "whisper_small_int8",
            "whisper_large_v3_turbo_int8",
            MODEL_ID,
        ] {
            assert_eq!(chosen(id), id);
        }
    }

    /// Un reconnaisseur factice : ne charge ni ne lit rien.
    struct Mute;

    impl dysflow::stt::recognizer::Recognizer for Mute {
        fn load(&self, _: &std::path::Path) -> anyhow::Result<()> {
            Ok(())
        }
        fn warm_up(&self) -> anyhow::Result<()> {
            Ok(())
        }
        fn transcribe(
            &self,
            _: &[f32],
            _: &str,
            _: &dysflow::tts::Cancel,
        ) -> anyhow::Result<String> {
            Ok(String::new())
        }
        fn release(&self) {}
    }

    fn mute() -> Arc<Kept> {
        let recognizer: Arc<dyn dysflow::stt::recognizer::Recognizer> = Arc::new(Mute);
        Arc::new(Kept::new(recognizer, None))
    }

    #[test]
    fn a_new_choice_drops_the_kept_model() {
        let engine = CoreEngine::new(10);
        assert_eq!(engine.model_id(), MODEL_ID);
        engine.keep(MODEL_ID, mute());
        // Le même modèle : gardé, rien ne se recharge.
        engine.set_model(MODEL_ID);
        assert!(engine.kept_for(MODEL_ID).is_some());
        // Un autre : le gardé est lâché, le choix suit.
        engine.set_model("whisper_small_int8");
        assert_eq!(engine.model_id(), "whisper_small_int8");
        assert!(engine.kept_for(MODEL_ID).is_none());
        assert!(engine.kept_for("whisper_small_int8").is_none());
        // Un choix inconnu revient à Parakeet, comme la config.
        engine.set_model("inconnu");
        assert_eq!(engine.model_id(), MODEL_ID);
    }

    /// Le modèle change pendant une dictée : elle garde le sien (son
    /// `Holder`, pris au démarrage), la suivante prend le nouveau.
    #[test]
    fn a_dictation_in_progress_keeps_its_model() {
        let engine = CoreEngine::new(10);
        engine.keep(MODEL_ID, mute());
        let in_use = engine.kept_for(MODEL_ID).expect("pris au démarrage");
        engine.set_model("whisper_large_v3_turbo_int8");
        assert!(engine.kept_for(MODEL_ID).is_none(), "le moteur l'a lâché");
        assert_eq!(Arc::strong_count(&in_use), 1, "la dictée le tient seule");
        // Toujours utilisable par la dictée qui le tient.
        use dysflow::stt::recognizer::Recognizer as _;
        assert!(in_use
            .prepare(std::path::Path::new("modele"), &|| {})
            .is_ok());
        assert!(in_use
            .transcribe(&[0.0; 16], "auto", &dysflow::tts::Cancel::never())
            .is_ok());
        assert_eq!(engine.model_id(), "whisper_large_v3_turbo_int8");
    }

    #[test]
    fn the_fake_engine_follows_the_choice() {
        let fake = FakeEngine::new(ModelState::Installed);
        assert_eq!(fake.model_id(), MODEL_ID);
        fake.set_model("whisper_small_int8");
        assert_eq!(fake.model_id(), "whisper_small_int8");
        fake.set_model("kokoro_82m_int8");
        assert_eq!(fake.model_id(), MODEL_ID);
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
