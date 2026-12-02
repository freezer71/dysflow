//! Whisper small et large-v3-turbo int8 par sherpa-onnx, sur le processeur :
//! la dictée sous Windows et Linux, et au terminal du Mac.
//!
//! La langue de la dictée est passée au modèle, flux par flux ; sans langue
//! connue (`"auto"`, `""`), c'est celle de l'interface (`whisper_lang`) :
//! Whisper ne détecte jamais seul.

use crate::stt::recognizer::{interface_code, whisper_lang, Recognizer};
use crate::stt::sherpa::{model_file, same_runtime, VAD_SAMPLE_RATE};
use crate::tts::Cancel;
use anyhow::{Context, Result};
use std::path::Path;
use std::sync::Mutex;

/// Les trois fichiers d'un Whisper de sherpa-onnx, dans le dossier du paquet
/// (les noms de `src/models.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhisperFiles {
    pub encoder: &'static str,
    pub decoder: &'static str,
    pub tokens: &'static str,
}

impl WhisperFiles {
    fn all(self) -> [&'static str; 3] {
        [self.encoder, self.decoder, self.tokens]
    }
}

/// Moins d'audio que cela (0,1 s, le minimum de `Dictation`) : aucun texte,
/// sans appeler sherpa-onnx (la même borne que Parakeet).
pub const MIN_SAMPLES: usize = 1_600;

/// Le plafond de jetons par seconde d'audio que sherpa-onnx laisse à Whisper
/// (6 par défaut : une parole rapide était coupée, mesuré sur fr.wav
/// accéléré 1,25×). 15 borne encore une invention longue.
pub const MAX_TOKENS_PER_SECOND: &str = "15";

/// Whisper int8. Un énoncé entier en entrée, son texte en sortie. Whisper
/// ne lit que les [`WHISPER_MAX_SAMPLES`] premiers échantillons et jette le
/// reste sans rien dire : la découpe borne chaque énoncé bien en deçà (essai
/// `every_utterance_fits_whisper_s_window`).
///
/// [`WHISPER_MAX_SAMPLES`]: crate::stt::segmenter::WHISPER_MAX_SAMPLES
///
/// Des contrats de `Recognizer`, `prepare`, `hold` et `memory` gardent leur
/// défaut, comme `ParakeetSherpa` ; `rereads` dépend du modèle.
pub struct WhisperSherpa {
    files: WhisperFiles,
    pub(crate) threads: i32,
    runtime: fn() -> Result<String>,
    recognizer: Mutex<Option<sherpa_onnx::OfflineRecognizer>>,
}

impl WhisperSherpa {
    /// Le paquet `whisper_small_int8`.
    pub const SMALL: WhisperFiles = WhisperFiles {
        encoder: "small-encoder.int8.onnx",
        decoder: "small-decoder.int8.onnx",
        tokens: "small-tokens.txt",
    };

    /// Le paquet `whisper_large_v3_turbo_int8`.
    pub const TURBO: WhisperFiles = WhisperFiles {
        encoder: "turbo-encoder.int8.onnx",
        decoder: "turbo-decoder.int8.onnx",
        tokens: "turbo-tokens.txt",
    };

    /// `threads` : `engine.threads`, au plus 4, au moins 1.
    pub fn new(files: WhisperFiles, threads: u32) -> Self {
        Self::with_runtime(files, threads, same_runtime)
    }

    /// L'abandon est vérifié avant et après le calcul : sherpa-onnx ne
    /// l'interrompt pas en route. Moins de `MIN_SAMPLES` : aucun texte, sans
    /// appeler sherpa-onnx. La langue va toujours au flux : celle de la
    /// dictée, sinon celle de l'interface (`whisper_lang`). Le texte rendu est celui de
    /// Whisper, inventions comprises.
    fn transcribe_raw(&self, samples: &[f32], language: &str, cancel: &Cancel) -> Result<String> {
        cancel.check()?;
        let guard = self.recognizer.lock().unwrap_or_else(|e| e.into_inner());
        cancel.check()?;
        let recognizer = guard.as_ref().context(crate::tr!(
            "Whisper model not loaded",
            "modèle Whisper non chargé"
        ))?;
        if samples.len() < MIN_SAMPLES {
            return Ok(String::new());
        }
        let stream = recognizer.create_stream();
        stream.set_option("language", whisper_lang(language, interface_code()));
        // Sans condition : `has_option` dit seulement si la clé a déjà été
        // posée sur ce flux (faux sur un flux neuf, vrai après `set_option` ;
        // mesuré sur sherpa-onnx 2.0.2), pas si sherpa-onnx la connaît.
        stream.set_option("max_tokens_per_second", MAX_TOKENS_PER_SECOND);
        stream.accept_waveform(VAD_SAMPLE_RATE as i32, samples);
        recognizer.decode(&stream);
        cancel.check()?;
        let result = stream.get_result().context(crate::tr!(
            "Whisper gives no result",
            "Whisper ne rend aucun résultat"
        ))?;
        Ok(result.text.trim().to_string())
    }

    /// `new`, la vérification d'ONNX Runtime passée en argument : les essais
    /// ne touchent pas à celle, gardée, du processus.
    fn with_runtime(files: WhisperFiles, threads: u32, runtime: fn() -> Result<String>) -> Self {
        Self {
            files,
            threads: threads.clamp(1, 4) as i32,
            runtime,
            recognizer: Mutex::new(None),
        }
    }
}

/// `text`, ou rien s'il ne reste aucun mot une fois retirés les passages
/// entre `[…]`, `(…)` ou `*…*` et la ponctuation : ce que Whisper invente
/// sur un silence (« [Bruit de la porte] », « ... »). Un texte qui garde un
/// mot est rendu tel quel, ses parenthèses comprises. Aucune liste de
/// formules : une phrase en mots passe toujours.
pub fn heard_or_nothing(text: &str) -> &str {
    // Les passages entre crochets et parenthèses (imbriqués compris), puis
    // entre astérisques, sont sautés ; un passage ouvert jusqu'au bout l'est
    // aussi.
    let mut depth = 0usize;
    let mut starred = false;
    let has_word = text.chars().any(|c| {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            '*' => starred = !starred,
            _ => return depth == 0 && !starred && c.is_alphanumeric(),
        }
        false
    });
    if has_word {
        text
    } else {
        ""
    }
}

impl Recognizer for WhisperSherpa {
    /// Vérifie d'abord ONNX Runtime (deux copies différentes : refusé avant
    /// de lire le modèle), puis chaque fichier, nommé s'il manque.
    fn load(&self, model_dir: &Path) -> Result<()> {
        // Avant que sherpa-onnx ne crée son environnement ONNX Runtime, même
        // quand `runtime` n'est pas `same_runtime` (les essais).
        crate::tts::kokoro::onnx::disable_telemetry();
        (self.runtime)()?;
        let [encoder, decoder, tokens] = self
            .files
            .all()
            .map(|file| model_file(&model_dir.join(file)));
        let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
        // La langue n'est pas fixée ici : elle passe par flux (`transcribe`).
        config.model_config.whisper = sherpa_onnx::OfflineWhisperModelConfig {
            encoder: Some(encoder?),
            decoder: Some(decoder?),
            language: None,
            task: Some("transcribe".to_string()),
            tail_paddings: 300,
            enable_token_timestamps: false,
            enable_segment_timestamps: false,
        };
        config.model_config.tokens = Some(tokens?);
        config.model_config.num_threads = self.threads;
        config.model_config.provider = Some("cpu".to_string());
        let recognizer = sherpa_onnx::OfflineRecognizer::create(&config).with_context(|| {
            crate::tr!(
                en = "sherpa-onnx cannot load Whisper from {}",
                fr = "sherpa-onnx ne charge pas Whisper depuis {}",
                model_dir.display()
            )
        })?;
        *self.recognizer.lock().unwrap_or_else(|e| e.into_inner()) = Some(recognizer);
        Ok(())
    }

    /// Une demi-seconde de silence : le premier vrai énoncé ne paie pas la
    /// mise en route d'ONNX Runtime.
    fn warm_up(&self) -> Result<()> {
        self.transcribe(&[0.0; VAD_SAMPLE_RATE as usize / 2], "", &Cancel::never())
            .map(|_| ())
    }

    /// `transcribe_raw`, sans ce que Whisper invente sur un silence
    /// (`heard_or_nothing`).
    fn transcribe(&self, samples: &[f32], language: &str, cancel: &Cancel) -> Result<String> {
        let raw = self.transcribe_raw(samples, language, cancel)?;
        Ok(heard_or_nothing(&raw).to_string())
    }

    fn release(&self) {
        *self.recognizer.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Aucun Whisper ne relit l'énoncé en cours : le texte arrive à chaque
    /// pause. Mesuré sur un i7-10700K, 4 fils (`cost_per_call_by_audio_length`),
    /// un appel sur 1 s d'audio coûte 0,44 s (small) et 0,69 s (turbo) : small
    /// passe sous le seuil de 0,5 s du Ruling 13 de 12 % seulement, ce qu'un
    /// portable plus lent ne tiendrait pas. Les relectures d'un audio coupé
    /// inventent aussi des fins de phrase.
    fn rereads(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stt::sherpa::sample::{french, model_dir, FRENCH_SAMPLE};
    use std::path::PathBuf;

    fn same() -> Result<String> {
        Ok("1.31.0".to_string())
    }

    fn two_copies() -> Result<String> {
        crate::stt::sherpa::check_same_runtime("1.31.0", "1.28.2").map(|()| "1.31.0".to_string())
    }

    /// Les deux paquets : le dossier de leur famille sous `DYSFLOW_MODELS`, et
    /// leurs fichiers.
    const MODELS: [(&str, WhisperFiles); 2] = [
        ("whisper_small_4bit", WhisperSherpa::SMALL),
        ("whisper_large_v3_turbo_4bit", WhisperSherpa::TURBO),
    ];

    /// Un dossier de modèle aux fichiers vides, sauf `missing`.
    fn model_without(name: &str, files: WhisperFiles, missing: &str) -> PathBuf {
        let dir = crate::paths::test_scratch(&format!("sherpa-whisper-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for file in files.all().iter().filter(|f| **f != missing) {
            std::fs::write(dir.join(file), b"").unwrap();
        }
        dir
    }

    #[test]
    fn a_missing_model_file_is_named() {
        for (_, files) in MODELS {
            for missing in files.all() {
                let dir = model_without("fichier-absent", files, missing);
                let err = WhisperSherpa::with_runtime(files, 4, same)
                    .load(&dir)
                    .unwrap_err()
                    .to_string();
                assert!(err.contains(missing), "{missing} : {err}");
                std::fs::remove_dir_all(&dir).ok();
            }
        }
    }

    #[test]
    fn two_different_runtimes_are_refused_before_loading() {
        // Le dossier n'existe pas : seule la vérification d'ORT peut parler.
        let dir = crate::paths::test_scratch("sherpa-whisper-jamais-cree");
        let err = WhisperSherpa::with_runtime(WhisperSherpa::SMALL, 4, two_copies)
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
            assert_eq!(
                WhisperSherpa::new(WhisperSherpa::TURBO, threads).threads,
                expected
            );
        }
    }

    #[test]
    fn no_whisper_rereads_the_open_utterance() {
        assert!(!WhisperSherpa::new(WhisperSherpa::SMALL, 4).rereads());
        assert!(!WhisperSherpa::new(WhisperSherpa::TURBO, 4).rereads());
    }

    #[test]
    fn transcribing_before_loading_is_an_error() {
        let err = WhisperSherpa::with_runtime(WhisperSherpa::SMALL, 1, same)
            .transcribe(&[0.0; 160], "fr", &Cancel::never())
            .unwrap_err();
        assert!(err.to_string().contains("Whisper"), "{err}");
    }

    /// Lancés à la main (sans `--` : le binaire est celui des tests), avec
    /// `DYSFLOW_MODELS/whisper_small_4bit/`,
    /// `DYSFLOW_MODELS/whisper_large_v3_turbo_4bit/` et
    /// `DYSFLOW_MODELS/parakeet_tdt_v3_int8/test_wavs/fr.wav` :
    ///
    ///   DYSFLOW_MODELS=… target/…/dysflow_lib_tests stt::sherpa::whisper --ignored --nocapture
    ///
    /// Le texte entendu et le temps de calcul par seconde d'audio sont
    /// imprimés pour chaque modèle.
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn whisper_reads_the_french_sample() {
        let samples = french();
        let audio = samples.len() as f64 / f64::from(VAD_SAMPLE_RATE);
        for (folder, files) in MODELS {
            let dir = model_dir(folder);
            let whisper = WhisperSherpa::new(files, 4);
            let start = std::time::Instant::now();
            whisper.load(&dir).unwrap();
            let loaded = start.elapsed();
            whisper.warm_up().unwrap();
            let start = std::time::Instant::now();
            let heard = whisper
                .transcribe(&samples, "fr", &Cancel::never())
                .unwrap();
            let spent = start.elapsed().as_secs_f64();
            let wer = crate::stt::wer::wer(FRENCH_SAMPLE, &heard);
            println!(
                "{folder} : chargé en {:.2} s ; {spent:.2} s pour {audio:.2} s d'audio ({:.3} s par seconde) ; WER {wer:.3} : {heard}",
                loaded.as_secs_f64(),
                spent / audio
            );
            assert!(wer <= 0.15, "{folder} : WER {wer:.3} : {heard}");
            whisper.release();
        }
    }

    /// Une mesure (Ruling 13) : le temps d'un appel à `transcribe` pour 0,3,
    /// 1, 3 et 12 s d'audio (le début de fr.wav ; pour 12 s, fr.wav répété
    /// avec une demi-seconde de silence entre deux phrases, comme une
    /// dictée), sur small, turbo et Parakeet int8 en repère, 4 fils, après
    /// `warm_up`. Cinq appels par longueur : le plus court, le médian et le
    /// plus long sont imprimés. C'est elle qui dit si Whisper peut relire un
    /// énoncé en cours (`Recognizer::rereads`).
    #[test]
    #[ignore = "demande les modèles (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn cost_per_call_by_audio_length() {
        use crate::stt::sherpa::parakeet::ParakeetSherpa;
        let rate = VAD_SAMPLE_RATE as usize;
        let sample = [french(), vec![0.0; rate / 2]].concat();
        let lengths: Vec<(&str, Vec<f32>)> = [
            ("0,3 s", rate * 3 / 10),
            ("1 s", rate),
            ("3 s", rate * 3),
            ("12 s", rate * 12),
        ]
        .into_iter()
        .map(|(name, n)| (name, sample.iter().copied().cycle().take(n).collect()))
        .collect();
        let models: Vec<(&str, Box<dyn Recognizer>)> = vec![
            ("parakeet_tdt_v3_int8", Box::new(ParakeetSherpa::new(4))),
            (
                "whisper_small_4bit",
                Box::new(WhisperSherpa::new(WhisperSherpa::SMALL, 4)),
            ),
            (
                "whisper_large_v3_turbo_4bit",
                Box::new(WhisperSherpa::new(WhisperSherpa::TURBO, 4)),
            ),
        ];
        for (folder, recognizer) in models {
            recognizer.load(&model_dir(folder)).unwrap();
            recognizer.warm_up().unwrap();
            for (name, audio) in &lengths {
                let mut spent: Vec<f64> = (0..5)
                    .map(|_| {
                        let start = std::time::Instant::now();
                        recognizer
                            .transcribe(audio, "fr", &Cancel::never())
                            .unwrap();
                        start.elapsed().as_secs_f64()
                    })
                    .collect();
                spent.sort_by(f64::total_cmp);
                let heard = recognizer
                    .transcribe(audio, "fr", &Cancel::never())
                    .unwrap();
                println!(
                    "MESURE {folder} | {name} | min {:.3} s | médiane {:.3} s | max {:.3} s | {heard}",
                    spent[0], spent[2], spent[4]
                );
            }
            recognizer.release();
        }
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
    /// Whisper rend sur un silence seul est noté ici. 5 s de zéros, puis 5 s
    /// de bruit blanc très faible, langue `"fr"` : aucun texte attendu.
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn whisper_says_nothing_on_silence() {
        let five = 5 * VAD_SAMPLE_RATE as usize;
        let mut failures = Vec::new();
        for (folder, files) in MODELS {
            let whisper = WhisperSherpa::new(files, 4);
            whisper.load(&model_dir(folder)).unwrap();
            for (what, samples) in [
                ("5 s de zéros", vec![0.0; five]),
                ("5 s de bruit blanc à 0,001", white_noise(five, 0.001)),
            ] {
                for language in ["fr", "auto"] {
                    let raw = whisper
                        .transcribe_raw(&samples, language, &Cancel::never())
                        .unwrap();
                    let heard = whisper
                        .transcribe(&samples, language, &Cancel::never())
                        .unwrap();
                    let written = whisper_lang(language, interface_code());
                    println!(
                        "{folder}, {what}, {language:?} (écrit en {written}) : brut {raw:?}, rendu {heard:?}"
                    );
                    if !heard.is_empty() {
                        failures.push(format!("{folder}, {what}, {language:?} : {heard:?}"));
                    }
                }
            }
            whisper.release();
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// fr.wav accéléré : ramené de 16 kHz à `rate`, puis lu comme du 16 kHz.
    fn sped_up(samples: &[f32], rate: i32) -> Vec<f32> {
        sherpa_onnx::LinearResampler::create(VAD_SAMPLE_RATE as i32, rate)
            .unwrap()
            .resample(samples, true)
    }

    /// Une parole rapide n'est pas coupée par le plafond de jetons de
    /// sherpa-onnx : fr.wav accéléré 1,25× et 1,5×, texte entier. Un
    /// avertissement de plafond, s'il y en a, s'imprime sur la sortie
    /// d'erreur (la bibliothèque C l'écrit elle-même).
    #[test]
    #[ignore = "demande le modèle (DYSFLOW_MODELS) et la bibliothèque de sherpa-onnx"]
    fn fast_speech_is_not_cut_short() {
        let samples = french();
        let ending = crate::stt::wer::words("pour lui");
        for (folder, files) in MODELS {
            let whisper = WhisperSherpa::new(files, 4);
            whisper.load(&model_dir(folder)).unwrap();
            for (speed, rate) in [("1,25×", 12_800), ("1,5×", 10_667)] {
                let fast = sped_up(&samples, rate);
                let heard = whisper.transcribe(&fast, "fr", &Cancel::never()).unwrap();
                let wer = crate::stt::wer::wer(FRENCH_SAMPLE, &heard);
                let words = crate::stt::wer::words(&heard);
                println!(
                    "{folder}, {speed} ({:.2} s) : WER {wer:.3} : {heard}",
                    fast.len() as f64 / f64::from(VAD_SAMPLE_RATE)
                );
                assert!(wer <= 0.15, "{folder}, {speed} : WER {wer:.3} : {heard}");
                assert!(
                    words.ends_with(&ending),
                    "{folder}, {speed} : coupé : {heard}"
                );
            }
            whisper.release();
        }
    }

    #[test]
    fn a_text_made_only_of_noise_tags_or_punctuation_is_nothing() {
        for invented in [
            "[Bruit de la porte]",
            "(Bruit de la porte)",
            "...",
            "…",
            "[Musique]",
            "*rires*",
            " [Musique] … (applaudissements) ",
        ] {
            assert_eq!(heard_or_nothing(invented), "", "{invented:?}");
        }
    }

    #[test]
    fn a_text_with_words_is_kept_unchanged() {
        for dictated in [
            "Bonjour (rire)",
            "Il a dit : « oui ».",
            "Merci d'avoir regardé",
        ] {
            assert_eq!(heard_or_nothing(dictated), dictated);
        }
    }

    #[test]
    fn words_around_a_parenthesis_are_kept() {
        assert_eq!(heard_or_nothing("Il (le chat) dort"), "Il (le chat) dort");
    }

    #[test]
    fn a_number_alone_is_kept() {
        assert_eq!(heard_or_nothing("12"), "12");
    }

    /// Le coût accepté du Ruling 7 : une parenthèse ouverte jamais fermée
    /// cache tout ce qui la suit, comme une invention « (Bruit… » coupée.
    /// Une dictée qui commence ainsi est perdue en entier.
    #[test]
    fn an_unclosed_opening_parenthesis_hides_the_whole_dictation_accepted_cost() {
        assert_eq!(heard_or_nothing("(Il dort"), "");
        assert_eq!(heard_or_nothing("[Il dort"), "");
        // Un mot avant l'ouvrante garde tout le texte.
        assert_eq!(heard_or_nothing("Il dort (ou pas"), "Il dort (ou pas");
    }

    /// Dans l'enfant : le dossier du modèle et le nombre d'échantillons du
    /// début de l'audio à lire, séparés par une espace.
    const CHILD: &str = "DYSFLOW_WHISPER_CHILD";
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
            let child = child.into_string().unwrap();
            let (folder, n) = child.split_once(' ').unwrap();
            let n: usize = n.parse().unwrap();
            let (_, files) = MODELS.into_iter().find(|(f, _)| *f == folder).unwrap();
            let whisper = WhisperSherpa::new(files, 1);
            whisper.load(&model_dir(folder)).unwrap();
            let heard = whisper
                .transcribe(&samples[..n], "fr", &Cancel::never())
                .unwrap();
            println!("{CHILD_HEARD}{heard:?}");
            return;
        }
        for (folder, _) in MODELS {
            for n in [0, 1, MIN_SAMPLES / 2, MIN_SAMPLES - 1, MIN_SAMPLES] {
                let out = std::process::Command::new(std::env::current_exe().unwrap())
                    .args([
                        "stt::sherpa::whisper::tests::a_short_utterance_gives_no_text_and_never_aborts",
                        "--exact",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env(CHILD, format!("{folder} {n}"))
                    .output()
                    .unwrap();
                let stdout = String::from_utf8_lossy(&out.stdout);
                assert!(
                    out.status.success(),
                    "{folder}, {n} échantillons : {:?}\n{stdout}\n{}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                );
                let heard = stdout
                    .lines()
                    .find_map(|l| l.strip_prefix(CHILD_HEARD))
                    .unwrap_or_else(|| {
                        panic!("{folder}, {n} échantillons : l'enfant n'a rien dit\n{stdout}")
                    });
                if n < MIN_SAMPLES {
                    assert_eq!(heard, "\"\"", "{folder}, {n} échantillons");
                }
            }
        }
    }
}
