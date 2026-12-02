//! Les contrats des reconnaisseurs. Audio : 16 kHz, mono, `f32`.

use crate::tts::Cancel;
use anyhow::Result;
use std::path::Path;
use std::time::{Duration, Instant};

/// Le code nu d'une langue de dictée, celui que Whisper et Canary
/// attendent : `"fr"`, `"fr-FR"`, `"fr_FR"` et `"French"` donnent `"fr"` ; de
/// même l'anglais, l'espagnol et l'allemand. `"auto"`, `""` ou une langue
/// inconnue : `None`, le modèle reconnaît alors la langue seul.
pub fn dictation_code(language: &str) -> Option<&'static str> {
    let bare = language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match bare.as_str() {
        "fr" | "french" => Some("fr"),
        "en" | "english" => Some("en"),
        "es" | "spanish" => Some("es"),
        "de" | "german" => Some("de"),
        _ => None,
    }
}

/// La langue que Whisper écrit : celle de la dictée (`dictation_code`),
/// sinon `interface` (`"fr"` ou `"en"`, la langue de l'interface). Whisper ne
/// détecte jamais seul : sur un souffle, la détection invente de l'anglais
/// ou d'autres écritures dans un texte français.
#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
pub(crate) fn whisper_lang(language: &str, interface: &'static str) -> &'static str {
    dictation_code(language).unwrap_or(interface)
}

/// La langue de l'interface, en code nu (`"fr"` ou `"en"`).
#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
pub(crate) fn interface_code() -> &'static str {
    match crate::i18n::ui_lang() {
        crate::i18n::UiLang::Fr => "fr",
        crate::i18n::UiLang::En => "en",
    }
}

/// Un reconnaisseur par lot : un énoncé entier en entrée, son texte en sortie.
pub trait Recognizer: Send + Sync {
    fn load(&self, model_dir: &Path) -> Result<()>;
    fn warm_up(&self) -> Result<()>;
    fn transcribe(&self, samples: &[f32], language: &str, cancel: &Cancel) -> Result<String>;
    fn release(&self);

    /// Charge `model_dir` s'il ne l'est pas déjà. `will_load` est appelé juste
    /// avant un vrai chargement. Rend sa durée ; `None` : le modèle était déjà
    /// là. Par défaut, chaque appel est un vrai chargement ; `Holder` garde le
    /// modèle d'une dictée à l'autre.
    fn prepare(&self, model_dir: &Path, will_load: &dyn Fn()) -> Result<Option<Duration>> {
        will_load();
        let start = Instant::now();
        self.load(model_dir)?;
        Ok(Some(start.elapsed()))
    }

    /// Le modèle reste chargé tant que la garde vit : une dictée la prend, si
    /// longues que soient ses pauses. Par défaut, rien à garder.
    fn hold(&self) -> Hold {
        Hold::none()
    }

    /// La mémoire que le modèle occupe, en octets, s'il la connaît.
    fn memory(&self) -> Option<u64> {
        None
    }

    /// Vrai si la dictée peut relire l'énoncé en cours pour montrer un texte
    /// provisoire (`Dictation`, au rythme de `Rolling`). Faux pour un modèle
    /// dont un seul appel coûte trop, même sur un audio court : le texte
    /// arrive alors à la fin de chaque énoncé. Par défaut, vrai.
    fn rereads(&self) -> bool {
        true
    }
}

/// Un reconnaisseur partagé est un reconnaisseur : `Holder` garde ainsi
/// celui que `stt::recognizer_for` rend. Tout passe au reconnaisseur, ses
/// méthodes par défaut comprises.
impl Recognizer for std::sync::Arc<dyn Recognizer> {
    fn load(&self, model_dir: &Path) -> Result<()> {
        (**self).load(model_dir)
    }
    fn warm_up(&self) -> Result<()> {
        (**self).warm_up()
    }
    fn transcribe(&self, samples: &[f32], language: &str, cancel: &Cancel) -> Result<String> {
        (**self).transcribe(samples, language, cancel)
    }
    fn release(&self) {
        (**self).release()
    }
    fn prepare(&self, model_dir: &Path, will_load: &dyn Fn()) -> Result<Option<Duration>> {
        (**self).prepare(model_dir, will_load)
    }
    fn hold(&self) -> Hold {
        (**self).hold()
    }
    fn memory(&self) -> Option<u64> {
        (**self).memory()
    }
    fn rereads(&self) -> bool {
        (**self).rereads()
    }
}

/// Un reconnaisseur en flux : il ouvre un flux par dictée.
pub trait StreamingRecognizer: Send + Sync {
    fn load(&self, model_dir: &Path) -> Result<()>;
    fn warm_up(&self) -> Result<()>;
    fn open_stream(&self, language: &str) -> Result<Box<dyn RecognizerStream>>;
    fn release(&self);

    /// Comme `Recognizer::prepare`.
    fn prepare(&self, model_dir: &Path, will_load: &dyn Fn()) -> Result<Option<Duration>> {
        will_load();
        let start = Instant::now();
        self.load(model_dir)?;
        Ok(Some(start.elapsed()))
    }

    /// Comme `Recognizer::hold`.
    fn hold(&self) -> Hold {
        Hold::none()
    }

    /// Comme `Recognizer::memory`.
    fn memory(&self) -> Option<u64> {
        None
    }
}

/// Un flux ouvert par `StreamingRecognizer::open_stream`.
pub trait RecognizerStream: Send {
    /// Donne des échantillons ; rend le texte nouveau depuis l'appel précédent.
    fn feed(&mut self, samples: &[f32]) -> Result<String>;
    /// Termine le flux ; rend le texte entier.
    fn finish(&mut self) -> Result<String>;
}

/// Une garde rendue par `hold` : la lâcher (la laisser tomber) rend le modèle
/// libre d'être libéré.
#[must_use = "la garde lâchée tout de suite ne garde rien"]
pub struct Hold(Option<Box<dyn FnOnce() + Send>>);

impl Hold {
    /// Rien à garder.
    pub fn none() -> Self {
        Self(None)
    }

    /// `let_go` est appelé une fois, quand la garde tombe.
    pub fn new(let_go: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(let_go)))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(let_go) = self.0.take() {
            let_go();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[derive(Default)]
    struct Counted {
        loads: AtomicUsize,
        releases: AtomicUsize,
    }
    impl Recognizer for Counted {
        fn load(&self, _: &Path) -> Result<()> {
            self.loads.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn warm_up(&self) -> Result<()> {
            Ok(())
        }
        fn transcribe(&self, samples: &[f32], language: &str, _: &Cancel) -> Result<String> {
            Ok(format!("{} {language}", samples.len()))
        }
        fn release(&self) {
            self.releases.fetch_add(1, Ordering::SeqCst);
        }
        fn memory(&self) -> Option<u64> {
            Some(42)
        }
        fn rereads(&self) -> bool {
            false
        }
    }

    /// Le partagé passe tout au reconnaisseur, ses méthodes propres comprises
    /// (`memory` et `rereads`, et non leur défaut).
    #[test]
    fn a_shared_recognizer_forwards_everything() {
        let inner = Arc::new(Counted::default());
        let shared: Arc<dyn Recognizer> = inner.clone();
        assert!(shared.prepare(Path::new("/m"), &|| {}).unwrap().is_some());
        assert_eq!(inner.loads.load(Ordering::SeqCst), 1);
        assert_eq!(
            Recognizer::transcribe(&shared, &[0.0; 3], "fr", &Cancel::never()).unwrap(),
            "3 fr"
        );
        assert_eq!(Recognizer::memory(&shared), Some(42));
        assert!(!Recognizer::rereads(&shared));
        Recognizer::release(&shared);
        assert_eq!(inner.releases.load(Ordering::SeqCst), 1);
        let holder = crate::stt::holder::Holder::new(shared, None);
        holder.prepare(Path::new("/m"), &|| {}).unwrap();
        assert_eq!(
            inner.loads.load(Ordering::SeqCst),
            2,
            "le Holder charge par lui"
        );
        assert_eq!(holder.memory(), Some(42));
        assert!(!holder.rereads());
    }

    #[test]
    fn auto_lets_whisper_detect() {
        assert_eq!(dictation_code("auto"), None);
        assert_eq!(dictation_code(""), None);
    }

    #[test]
    fn auto_takes_the_interface_language() {
        for language in ["auto", ""] {
            assert_eq!(whisper_lang(language, "fr"), "fr", "{language:?}");
            assert_eq!(whisper_lang(language, "en"), "en", "{language:?}");
        }
    }

    #[test]
    fn the_dictation_language_wins_over_the_interface() {
        assert_eq!(whisper_lang("en", "fr"), "en");
        assert_eq!(whisper_lang("fr-FR", "en"), "fr");
        assert_eq!(whisper_lang("German", "fr"), "de");
    }

    #[test]
    fn region_and_names_give_the_bare_code() {
        assert_eq!(dictation_code("fr-FR"), Some("fr"));
        assert_eq!(dictation_code("English"), Some("en"));
    }
}
