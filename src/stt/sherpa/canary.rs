//! Canary 180M Flash int8 par sherpa-onnx, sur le processeur : la dictée
//! sous Windows et Linux, et au terminal du Mac. Il reconnaît l'anglais,
//! l'espagnol, l'allemand et le français.
//!
//! La langue de Canary se fixe à la création du reconnaisseur (sherpa-onnx
//! n'a pas d'option par flux pour elle) : le reconnaisseur est recréé quand
//! la langue de la dictée change. Sans langue connue (`"auto"`, `""`), c'est
//! celle de l'interface (`canary_lang`) : Canary ne détecte jamais seul.

use crate::stt::recognizer::{dictation_code, interface_code, Recognizer};
use crate::stt::sherpa::{model_file, same_runtime, VAD_SAMPLE_RATE};
use crate::tts::Cancel;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Les fichiers du paquet `canary_180m_flash_int8`, dans son dossier.
pub const FILES: [&str; 3] = ["encoder.int8.onnx", "decoder.int8.onnx", "tokens.txt"];

/// Moins d'audio que cela (0,1 s, le minimum de `Dictation`) : aucun texte,
/// sans appeler sherpa-onnx (la borne de Parakeet).
pub const MIN_SAMPLES: usize = crate::stt::sherpa::parakeet::MIN_SAMPLES;

/// La langue que Canary écrit : celle de la dictée (`dictation_code`), sinon,
/// pour `"auto"` ou `""`, `interface` (`"fr"` ou `"en"`, la langue de
/// l'interface). Une autre langue est une erreur qui la nomme : jamais un
/// anglais silencieux à sa place.
pub(crate) fn canary_lang(language: &str, interface: &'static str) -> Result<&'static str> {
    if let Some(code) = dictation_code(language) {
        return Ok(code);
    }
    let bare = language.trim();
    if bare.is_empty() || bare.eq_ignore_ascii_case("auto") {
        return Ok(interface);
    }
    bail!(crate::tr!(
        en = "Canary does not know the language {bare} (only English, Spanish, German and French)",
        fr = "Canary ne connaît pas la langue {bare} (seulement l'anglais, l'espagnol, l'allemand et le français)"
    ))
}

/// Canary 180M Flash int8. Un énoncé entier en entrée (la découpe aux
/// silences le borne à 12 s), son texte en sortie.
///
/// Des contrats de `Recognizer`, `prepare`, `hold` et `memory` gardent leur
/// défaut, comme `ParakeetSherpa`.
pub struct CanarySherpa {
    pub(crate) threads: i32,
    runtime: fn() -> Result<String>,
    /// Le reconnaisseur et la langue qu'il écrit.
    recognizer: Mutex<Option<(&'static str, sherpa_onnx::OfflineRecognizer)>>,
    /// Le dossier chargé, pour recréer le reconnaisseur dans une autre
    /// langue. `None` : rien n'est chargé.
    dir: Mutex<Option<PathBuf>>,
}

impl CanarySherpa {
    /// `threads` : `engine.threads`, au plus 4, au moins 1.
    pub fn new(threads: u32) -> Self {
        Self::with_runtime(threads, same_runtime)
    }

    /// `new`, la vérification d'ONNX Runtime passée en argument : les essais
    /// ne touchent pas à celle, gardée, du processus.
    fn with_runtime(threads: u32, runtime: fn() -> Result<String>) -> Self {
        Self {
            threads: threads.clamp(1, 4) as i32,
            runtime,
            recognizer: Mutex::new(None),
            dir: Mutex::new(None),
        }
    }

    /// Le reconnaisseur de `dir`, qui écrit `language` (`src_lang` =
    /// `tgt_lang` : une transcription, jamais une traduction). Chaque fichier
    /// manquant est nommé.
    fn create(&self, dir: &Path, language: &'static str) -> Result<sherpa_onnx::OfflineRecognizer> {
        let [encoder, decoder, tokens] = FILES.map(|file| model_file(&dir.join(file)));
        let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
        config.model_config.canary = sherpa_onnx::OfflineCanaryModelConfig {
            encoder: Some(encoder?),
            decoder: Some(decoder?),
            src_lang: Some(language.to_string()),
            tgt_lang: Some(language.to_string()),
            use_pnc: true,
        };
        config.model_config.tokens = Some(tokens?);
        config.model_config.num_threads = self.threads;
        config.model_config.provider = Some("cpu".to_string());
        sherpa_onnx::OfflineRecognizer::create(&config).with_context(|| {
            crate::tr!(
                en = "sherpa-onnx cannot load Canary from {}",
                fr = "sherpa-onnx ne charge pas Canary depuis {}",
                dir.display()
            )
        })
    }
}

impl Recognizer for CanarySherpa {
    /// Vérifie d'abord ONNX Runtime (deux copies différentes : refusé avant
    /// de lire le modèle), puis chaque fichier, nommé s'il manque. Le
    /// reconnaisseur écrit d'abord la langue de l'interface (celle de
    /// `warm_up` et de `"auto"`).
    fn load(&self, model_dir: &Path) -> Result<()> {
        // Avant que sherpa-onnx ne crée son environnement ONNX Runtime, même
        // quand `runtime` n'est pas `same_runtime` (les essais).
        crate::tts::kokoro::onnx::disable_telemetry();
        (self.runtime)()?;
        let language = interface_code();
        let recognizer = self.create(model_dir, language)?;
        *self.recognizer.lock().unwrap_or_else(|e| e.into_inner()) = Some((language, recognizer));
        *self.dir.lock().unwrap_or_else(|e| e.into_inner()) = Some(model_dir.to_path_buf());
        Ok(())
    }

    /// Une demi-seconde de silence : le premier vrai énoncé ne paie pas la
    /// mise en route d'ONNX Runtime.
    fn warm_up(&self) -> Result<()> {
        self.transcribe(&[0.0; VAD_SAMPLE_RATE as usize / 2], "", &Cancel::never())
            .map(|_| ())
    }

    /// L'abandon est vérifié avant et après le calcul : sherpa-onnx ne
    /// l'interrompt pas en route. Moins de `MIN_SAMPLES` : aucun texte, sans
    /// appeler sherpa-onnx. Une autre langue que celle du reconnaisseur le
    /// recrée (l'ancien est lâché d'abord : jamais deux en mémoire).
    fn transcribe(&self, samples: &[f32], language: &str, cancel: &Cancel) -> Result<String> {
        cancel.check()?;
        let language = canary_lang(language, interface_code())?;
        let mut guard = self.recognizer.lock().unwrap_or_else(|e| e.into_inner());
        cancel.check()?;
        let dir = self.dir.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let dir = dir.context(crate::tr!(
            "Canary model not loaded",
            "modèle Canary non chargé"
        ))?;
        if samples.len() < MIN_SAMPLES {
            return Ok(String::new());
        }
        // `None` sous un dossier chargé : une recréation précédente a
        // échoué, elle est retentée.
        if guard.as_ref().map(|(written, _)| *written) != Some(language) {
            *guard = None;
            *guard = Some((language, self.create(&dir, language)?));
            cancel.check()?;
        }
        let (_, recognizer) = guard.as_ref().expect("créé juste au-dessus");
        let stream = recognizer.create_stream();
        stream.accept_waveform(VAD_SAMPLE_RATE as i32, samples);
        recognizer.decode(&stream);
        cancel.check()?;
        let result = stream.get_result().context(crate::tr!(
            "Canary gives no result",
            "Canary ne rend aucun résultat"
        ))?;
        Ok(result.text.trim().to_string())
    }

    fn release(&self) {
        *self.recognizer.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.dir.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stt::sherpa::sample::{french, model_dir, FRENCH_SAMPLE};

    fn same() -> Result<String> {
        Ok("1.31.0".to_string())
    }

    fn two_copies() -> Result<String> {
        crate::stt::sherpa::check_same_runtime("1.31.0", "1.28.2").map(|()| "1.31.0".to_string())
    }

    /// Le dossier du paquet sous `DYSFLOW_MODELS` (sa famille est son id).
    const FOLDER: &str = "canary_180m_flash_int8";

    #[test]
    fn auto_takes_the_interface_language() {
        assert_eq!(canary_lang("auto", "fr").unwrap(), "fr");
        assert_eq!(canary_lang("", "en").unwrap(), "en");
        assert_eq!(canary_lang("AUTO", "en").unwrap(), "en");
    }

    #[test]
    fn the_dictation_language_wins_over_the_interface() {
        assert_eq!(canary_lang("de-DE", "fr").unwrap(), "de");
        assert_eq!(canary_lang("en", "fr").unwrap(), "en");
        assert_eq!(canary_lang("Spanish", "en").unwrap(), "es");
        assert_eq!(canary_lang("fr_FR", "en").unwrap(), "fr");
    }

    #[test]
    fn a_language_canary_lacks_is_named() {
        for language in ["it", "pt-BR", "Japanese"] {
            let err = canary_lang(language, "fr").unwrap_err().to_string();
            assert!(err.contains(language), "{language} : {err}");
        }
    }

    /// Un dossier de modèle aux fichiers vides, sauf `missing`.
    fn model_without(name: &str, missing: &str) -> PathBuf {
        let dir = crate::paths::test_scratch(&format!("sherpa-canary-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for file in FILES.iter().filter(|f| **f != missing) {
            std::fs::write(dir.join(file), b"").unwrap();
        }
        dir
    }

    #[test]
    fn a_missing_model_file_is_named() {
        for missing in FILES {
            let dir = model_without("fichier-absent", missing);
            let err = CanarySherpa::with_runtime(4, same)
                .load(&dir)
                .unwrap_err()
                .to_string();
            assert!(err.contains(missing), "{missing} : {err}");
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn two_different_runtimes_are_refused_before_loading() {
        // Le dossier n'existe pas : seule la vérification d'ORT peut parler.
        let dir = crate::paths::test_scratch("sherpa-canary-jamais-cree");
        let err = CanarySherpa::with_runtime(4, two_copies)
            .load(&dir)
            .unwrap_err()
            .to_string();
        assert!(err.contains("1.31.0") && err.contains("1.28.2"), "{err}");
        assert!(
            !err.contains("encoder"),
            "refusé avant de chercher le modèle : {err}"
        );
    }

    #[test]
    fn at_most_four_threads_and_never_zero() {
        for (threads, expected) in [(8, 4), (4, 4), (2, 2), (0, 1)] {
            assert_eq!(CanarySherpa::new(threads).threads, expected);
        }
    }

    #[test]
    fn transcribing_before_loading_is_an_error() {
        let err = CanarySherpa::with_runtime(1, same)
            .transcribe(&[0.0; 160], "fr", &Cancel::never())
            .unwrap_err();
        assert!(err.to_string().contains("Canary"), "{err}");
    }

    /// Lancés à la main (sans `--` : le binaire est celui des tests), avec
    /// `DYSFLOW_MODELS/canary_180m_flash_int8/` et
    /// `DYSFLOW_MODELS/parakeet_tdt_v3_int8/test_wavs/fr.wav` :
    ///
    ///   DYSFLOW_MODELS=… target/…/dysflow_lib_tests stt::sherpa::canary --ignored --nocapture
    ///
    /// Le texte entendu et le temps de calcul par seconde d'audio sont
    /// imprimés.
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn canary_reads_the_french_sample() {
        let samples = french();
        let audio = samples.len() as f64 / f64::from(VAD_SAMPLE_RATE);
        let canary = CanarySherpa::new(4);
        let start = std::time::Instant::now();
        canary.load(&model_dir(FOLDER)).unwrap();
        let loaded = start.elapsed();
        canary.warm_up().unwrap();
        let start = std::time::Instant::now();
        let heard = canary.transcribe(&samples, "fr", &Cancel::never()).unwrap();
        let spent = start.elapsed().as_secs_f64();
        let wer = crate::stt::wer::wer(FRENCH_SAMPLE, &heard);
        println!(
            "{FOLDER} : chargé en {:.2} s ; {spent:.2} s pour {audio:.2} s d'audio ({:.3} s par seconde) ; WER {wer:.3} : {heard}",
            loaded.as_secs_f64(),
            spent / audio
        );
        assert!(wer <= 0.15, "WER {wer:.3} : {heard}");
        canary.release();
    }

    /// Changer de langue recrée le reconnaisseur : le temps est imprimé, et
    /// le français relu ensuite est entier.
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn a_language_change_reloads_and_reads_again() {
        let samples = french();
        let canary = CanarySherpa::new(4);
        canary.load(&model_dir(FOLDER)).unwrap();
        canary.warm_up().unwrap();
        for language in ["fr", "de", "en", "fr"] {
            let start = std::time::Instant::now();
            let heard = canary
                .transcribe(&samples, language, &Cancel::never())
                .unwrap();
            println!(
                "{language} : {:.2} s (recréation comprise si la langue change) : {heard}",
                start.elapsed().as_secs_f64()
            );
            if language == "fr" {
                let wer = crate::stt::wer::wer(FRENCH_SAMPLE, &heard);
                assert!(wer <= 0.15, "{language} : WER {wer:.3} : {heard}");
            }
        }
        canary.release();
    }

    /// Du bruit blanc d'amplitude `amplitude`, à graine fixe (xorshift32).
    fn white_noise(n: usize, amplitude: f32) -> Vec<f32> {
        let mut state: u32 = 0x9e37_79b9;
        (0..n)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * amplitude
            })
            .collect()
    }

    /// Une mesure : le détecteur ne laisse passer que la parole, mais ce que
    /// Canary rend sur un silence seul est noté ici (sherpa-onnx a sa propre
    /// garde, `kCanarySilenceFeatureAbsMax`). 5 s de zéros, puis 5 s de bruit
    /// blanc très faible, en `"fr"`, en `"auto"` et en `"en"` (l'interface
    /// anglaise, que le binaire d'essai ne donne pas) : aucun texte attendu.
    /// Le temps de chaque lecture est imprimé (recréation comprise quand la
    /// langue change).
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn canary_says_nothing_on_silence() {
        let five = 5 * VAD_SAMPLE_RATE as usize;
        let canary = CanarySherpa::new(4);
        canary.load(&model_dir(FOLDER)).unwrap();
        let mut failures = Vec::new();
        for (what, samples) in [
            ("5 s de zéros", vec![0.0; five]),
            ("5 s de bruit blanc à 0,001", white_noise(five, 0.001)),
        ] {
            for language in ["fr", "auto", "en"] {
                let start = std::time::Instant::now();
                let heard = canary
                    .transcribe(&samples, language, &Cancel::never())
                    .unwrap();
                let spent = start.elapsed().as_secs_f64();
                let written = canary_lang(language, interface_code()).unwrap();
                println!("{what}, {language:?} (écrit en {written}), {spent:.2} s : {heard:?}");
                if !heard.is_empty() {
                    failures.push(format!("{what}, {language:?} : {heard:?}"));
                }
            }
        }
        canary.release();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// fr.wav accéléré : ramené de 16 kHz à `rate`, puis lu comme du 16 kHz.
    fn sped_up(samples: &[f32], rate: i32) -> Vec<f32> {
        sherpa_onnx::LinearResampler::create(VAD_SAMPLE_RATE as i32, rate)
            .unwrap()
            .resample(samples, true)
    }

    /// Une parole rapide n'est pas coupée : fr.wav accéléré 1,25× et 1,5×,
    /// texte entier.
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn fast_speech_is_not_cut_short() {
        let samples = french();
        let ending = crate::stt::wer::words("pour lui");
        let canary = CanarySherpa::new(4);
        canary.load(&model_dir(FOLDER)).unwrap();
        for (speed, rate) in [("1,25×", 12_800), ("1,5×", 10_667)] {
            let fast = sped_up(&samples, rate);
            let heard = canary.transcribe(&fast, "fr", &Cancel::never()).unwrap();
            let wer = crate::stt::wer::wer(FRENCH_SAMPLE, &heard);
            let words = crate::stt::wer::words(&heard);
            println!(
                "{speed} ({:.2} s) : WER {wer:.3} : {heard}",
                fast.len() as f64 / f64::from(VAD_SAMPLE_RATE)
            );
            assert!(wer <= 0.15, "{speed} : WER {wer:.3} : {heard}");
            assert!(words.ends_with(&ending), "{speed} : coupé : {heard}");
        }
        canary.release();
    }

    /// Dans l'enfant : le nombre d'échantillons du début de l'audio à lire.
    const CHILD: &str = "DYSFLOW_CANARY_CHILD";
    /// Ce que l'enfant écrit devant le texte entendu (en `{:?}`).
    const CHILD_HEARD: &str = "ENFANT ENTEND ";

    /// Un énoncé trop court ne rend aucun texte, et n'arrête pas le
    /// processus. Chaque longueur est lue dans un processus enfant (ce même
    /// essai, `CHILD` posé) : un abandon y est un échec, pas la fin de la
    /// suite.
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn a_short_utterance_gives_no_text_and_never_aborts() {
        let samples = french();
        if let Some(child) = std::env::var_os(CHILD) {
            let n: usize = child.into_string().unwrap().parse().unwrap();
            let canary = CanarySherpa::new(1);
            canary.load(&model_dir(FOLDER)).unwrap();
            let heard = canary
                .transcribe(&samples[..n], "fr", &Cancel::never())
                .unwrap();
            println!("{CHILD_HEARD}{heard:?}");
            return;
        }
        for n in [0, 1, MIN_SAMPLES / 2, MIN_SAMPLES - 1, MIN_SAMPLES] {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "stt::sherpa::canary::tests::a_short_utterance_gives_no_text_and_never_aborts",
                    "--exact",
                    "--ignored",
                    "--nocapture",
                ])
                .env(CHILD, n.to_string())
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success(),
                "{n} échantillons : {:?}\n{stdout}\n{}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            let heard = stdout
                .lines()
                .find_map(|l| l.strip_prefix(CHILD_HEARD))
                .unwrap_or_else(|| panic!("{n} échantillons : l'enfant n'a rien dit\n{stdout}"));
            if n < MIN_SAMPLES {
                assert_eq!(heard, "\"\"", "{n} échantillons");
            }
        }
    }
}
