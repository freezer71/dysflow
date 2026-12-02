//! Voix Piper (VITS) : les phonèmes viennent de `dysflow-espeak`, jamais de
//! la crate `piper-phonemize` (GPL-3.0-or-later). Le moteur (`PiperEngine`)
//! passe par le TTS hors ligne de sherpa-onnx, sous `stt-sherpa`.

pub mod tokens;

/// La voix espeak-ng de chaque paquet : le champ `espeak.voice` du
/// `<voix>.onnx.json` de son dépôt, à la révision épinglée du catalogue.
/// Les deux valeurs existent dans l'`espeak-ng-data/lang` que
/// `scripts/build-espeak.sh` copie : `roa/fr` (langue `fr`) et
/// `gmw/en-GB-x-rp` (langue `en-gb-x-rp`).
#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
pub const ESPEAK_VOICES: [(&str, &str); 2] = [
    ("piper_fr_siwis_medium", "fr"),
    ("piper_en_gb_alba_medium", "en-gb-x-rp"),
];

#[cfg(feature = "stt-sherpa")]
pub use engine::{load, PiperEngine};

#[cfg(feature = "stt-sherpa")]
mod engine {
    use super::tokens::{sentences, Tokens};
    use super::ESPEAK_VOICES;
    use crate::models::ModelPackage;
    use crate::stt::sherpa::{model_file, same_runtime};
    use crate::sync::LockExt;
    use crate::tts::kokoro::phonemes::EspeakProcess;
    use crate::tts::{Cancel, PcmBuffer, Synthesis, TtsEngine, TtsParams, TtsSession};
    use anyhow::{anyhow, Context, Result};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    /// Ce que les sessions empruntent tour à tour : le modèle et espeak-ng.
    struct Shared {
        tts: sherpa_onnx::OfflineTts,
        espeak: EspeakProcess,
    }

    /// Une voix Piper chargée : un `OfflineTts` de sherpa-onnx et son
    /// `dysflow-espeak`, sous un verrou partagé (une session à la fois).
    pub struct PiperEngine {
        name: String,
        voice: &'static str,
        sample_rate: u32,
        language: String,
        tokens: Arc<Tokens>,
        shared: Arc<Mutex<Shared>>,
    }

    /// Charge la voix `package` depuis `dir` : son `<voix>.onnx` et son
    /// `tokens.txt`, `threads` fils (de 1 à 4).
    pub fn load(
        dir: &Path,
        package: &ModelPackage,
        threads: u32,
        phonemizer: EspeakProcess,
    ) -> Result<PiperEngine> {
        load_with(dir, package, threads, phonemizer, same_runtime)
    }

    /// `load`, la vérification d'ONNX Runtime passée en argument : les essais
    /// ne touchent pas à celle, gardée, du processus.
    pub(super) fn load_with(
        dir: &Path,
        package: &ModelPackage,
        threads: u32,
        phonemizer: EspeakProcess,
        runtime: fn() -> Result<String>,
    ) -> Result<PiperEngine> {
        // Avant que sherpa-onnx ne crée son environnement ONNX Runtime.
        crate::tts::kokoro::onnx::disable_telemetry();
        runtime()?;
        let model = model_file(&dir.join(package.file_name()))?;
        let tokens_path = model_file(&dir.join("tokens.txt"))?;
        let voice = ESPEAK_VOICES
            .iter()
            .find(|(id, _)| *id == package.id)
            .map(|(_, voice)| *voice)
            .with_context(|| {
                crate::tr!(
                    en = "no espeak-ng voice for {}",
                    fr = "aucune voix espeak-ng pour {}",
                    package.id
                )
            })?;
        let text = std::fs::read_to_string(&tokens_path)
            .with_context(|| crate::tr!(en = "reading {}", fr = "lecture de {}", tokens_path))?;
        let tokens = Tokens::parse(&text)?;
        let config = sherpa_onnx::OfflineTtsConfig {
            model: sherpa_onnx::OfflineTtsModelConfig {
                vits: sherpa_onnx::OfflineTtsVitsModelConfig {
                    model: Some(model),
                    tokens: Some(tokens_path),
                    lexicon: None,
                    data_dir: None,
                    noise_scale: 0.667,
                    noise_scale_w: 0.8,
                    length_scale: 1.0,
                    ..Default::default()
                },
                num_threads: threads.clamp(1, 4) as i32,
                provider: Some("cpu".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        let tts = sherpa_onnx::OfflineTts::create(&config).ok_or_else(|| {
            anyhow!(crate::tr!(
                en = "sherpa-onnx cannot load {} from {}",
                fr = "sherpa-onnx ne charge pas {} depuis {}",
                package.display_name.get(),
                dir.display()
            ))
        })?;
        let sample_rate = u32::try_from(tts.sample_rate())
            .ok()
            .filter(|rate| *rate > 0)
            .with_context(|| {
                crate::tr!(
                    "Piper gives no sample rate",
                    "Piper ne donne aucune fréquence"
                )
            })?;
        let language = tts.lang();
        Ok(PiperEngine {
            name: package.display_name.get().to_string(),
            voice,
            sample_rate,
            language,
            tokens: Arc::new(tokens),
            shared: Arc::new(Mutex::new(Shared {
                tts,
                espeak: phonemizer,
            })),
        })
    }

    impl PiperEngine {
        /// La fréquence du son rendu, celle du modèle.
        pub fn sample_rate(&self) -> u32 {
            self.sample_rate
        }

        /// La langue que le modèle déclare (`OfflineTts::lang`), vide s'il
        /// n'en dit rien.
        pub fn model_language(&self) -> &str {
            &self.language
        }
    }

    impl TtsEngine for PiperEngine {
        fn name(&self) -> String {
            self.name.clone()
        }

        fn open_session(&self) -> Result<Box<dyn TtsSession>> {
            Ok(Box::new(PiperSession {
                voice: self.voice,
                sample_rate: self.sample_rate,
                tokens: Arc::clone(&self.tokens),
                shared: Arc::clone(&self.shared),
            }))
        }

        /// Un seul `OfflineTts` sous un verrou : une deuxième session ne
        /// ferait qu'attendre.
        fn max_sessions(&self) -> usize {
            1
        }
    }

    struct PiperSession {
        voice: &'static str,
        sample_rate: u32,
        tokens: Arc<Tokens>,
        shared: Arc<Mutex<Shared>>,
    }

    impl PiperSession {
        /// `TtsParams.voice` et `language` ne changent rien : le modèle n'a
        /// qu'une voix, dans une langue.
        fn speak(&mut self, text: &str, cancel: &Cancel) -> Result<PcmBuffer> {
            cancel.check()?;
            let mut shared = self.shared.locked();
            let ipa = shared
                .espeak
                .phonemize_raw(self.voice, &[text.to_string()])?
                .into_iter()
                .next()
                .unwrap_or_default();
            let Some(phrases) = sentences(self.tokens.codepoints(&ipa)) else {
                // Rien à dire : le silence, sans appeler sherpa-onnx.
                return Ok(PcmBuffer::new(Vec::new(), self.sample_rate, 1));
            };
            let config = sherpa_onnx::GenerationConfig {
                phoneme_codepoints: Some(phrases),
                speed: 1.0,
                sid: 0,
                ..Default::default()
            };
            let watch = cancel.clone();
            let audio = shared.tts.generate_with_config(
                "",
                &config,
                Some(move |_: &[f32], _: f32| !watch.is_cancelled()),
            );
            // Un arrêt en route : abandon, pas échec.
            cancel.check()?;
            let audio = audio
                .with_context(|| crate::tr!("Piper gives no sound", "Piper ne rend aucun son"))?;
            Ok(PcmBuffer::new(
                audio.samples().to_vec(),
                self.sample_rate,
                1,
            ))
        }
    }

    impl TtsSession for PiperSession {
        fn synthesize(&mut self, text: &str, _params: &TtsParams) -> Result<PcmBuffer> {
            self.speak(text, &Cancel::never())
        }

        /// Redéfinie : `cancel` est consulté avant, par le rappel de
        /// sherpa-onnx, puis après. sherpa-onnx ne rappelle qu'après chaque
        /// lot de phrases, et on lui en donne une : le rappel vient à la fin
        /// du calcul, et un abandon en route jette le son plutôt que de
        /// l'écourter. L'abandon coûte peu : un paragraphe de 17 s de son se
        /// calcule en 0,5 s (4 fils, linux.me, mesuré le 29 nov. 2026).
        fn synthesize_cancellable(
            &mut self,
            text: &str,
            _words: &[String],
            _params: &TtsParams,
            cancel: &Cancel,
        ) -> Result<Synthesis> {
            Ok(Synthesis {
                pcm: self.speak(text, cancel)?,
                words: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tokens::Tokens;
    use super::ESPEAK_VOICES;
    use crate::tts::kokoro::phonemes::EspeakProcess;

    /// Le vrai `dysflow-espeak` et ses données, avec chacune des voix
    /// épinglées : un mot, puis une phrase ponctuée, et ce que le
    /// `tokens.txt` de la voix en garde (ce qui atteint sherpa-onnx).
    ///
    ///   DYSFLOW_ESPEAK=target/espeak/bin/dysflow-espeak DYSFLOW_ESPEAK_DATA=target/espeak/share \
    ///   DYSFLOW_MODELS=… cargo test --lib tts::piper -- --ignored --nocapture
    #[test]
    #[ignore = "demande dysflow-espeak (scripts/build-espeak.sh) et les tokens.txt (DYSFLOW_MODELS)"]
    fn each_pinned_espeak_voice_phonemizes_a_word() {
        let root = std::env::var_os("DYSFLOW_MODELS").expect("DYSFLOW_MODELS");
        let mut espeak = EspeakProcess::locate().expect("dysflow-espeak construit");
        let cases = [
            (
                "piper_fr_siwis_medium",
                "bonjour",
                "Bonjour, je lis ce texte. Puis : la suite !",
            ),
            (
                "piper_en_gb_alba_medium",
                "water",
                "Hello, I am reading this text. Then: the rest!",
            ),
        ];
        for (id, voice) in ESPEAK_VOICES {
            let (_, word, sentence) = cases.iter().find(|c| c.0 == id).unwrap();
            let path = std::path::Path::new(&root).join(id).join("tokens.txt");
            let tokens = Tokens::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let raw = espeak
                .phonemize_raw(voice, &[word.to_string(), sentence.to_string()])
                .unwrap();
            for (text, ipa) in [word, sentence].iter().zip(&raw) {
                let kept: String = tokens
                    .codepoints(ipa)
                    .into_iter()
                    .filter_map(|c| char::from_u32(c as u32))
                    .collect();
                println!("{id} ({voice}) « {text} » → espeak {ipa:?} → sherpa {kept:?}");
                assert!(
                    !kept.trim().is_empty(),
                    "{id} : rien de gardé pour « {text} »"
                );
            }
            let kept: String = tokens
                .codepoints(&raw[1])
                .into_iter()
                .filter_map(|c| char::from_u32(c as u32))
                .collect();
            for mark in [',', '.', ':', '!'] {
                assert!(
                    kept.contains(mark),
                    "{id} : « {mark} » n'atteint pas sherpa-onnx : {kept:?}"
                );
            }
            if voice == "en-gb-x-rp" {
                // L'anglais britannique (RP), pas l'américain : pas de r
                // battu ni de schwa rhotique dans « water ».
                assert!(
                    !raw[0].contains('ɾ') && !raw[0].contains('ɚ'),
                    "{id} : {:?}",
                    raw[0]
                );
            }
        }
    }

    #[cfg(feature = "stt-sherpa")]
    mod engine {
        use super::super::engine::load_with;
        use super::super::{load, PiperEngine};
        use crate::models::{ModelPackage, CATALOG};
        use crate::tts::kokoro::phonemes::EspeakProcess;
        use crate::tts::{is_cancelled, Cancel, TtsEngine, TtsParams};
        use anyhow::Result;
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::Instant;

        fn same() -> Result<String> {
            Ok("1.31.0".to_string())
        }

        fn two_copies() -> Result<String> {
            crate::stt::sherpa::check_same_runtime("1.31.0", "1.28.2")
                .map(|()| "1.31.0".to_string())
        }

        fn package(id: &str) -> &'static ModelPackage {
            CATALOG.iter().find(|p| p.id == id).unwrap()
        }

        /// Jamais lancé : les essais qui l'utilisent échouent avant.
        fn no_espeak() -> EspeakProcess {
            EspeakProcess::new(PathBuf::from("/nulle/part/dysflow-espeak"), None)
        }

        #[test]
        fn a_missing_voice_file_is_named() {
            let siwis = package("piper_fr_siwis_medium");
            for missing in [siwis.file_name(), "tokens.txt"] {
                let dir = crate::paths::test_scratch("piper-fichier-absent");
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(&dir).unwrap();
                for file in [siwis.file_name(), "tokens.txt"]
                    .into_iter()
                    .filter(|f| *f != missing)
                {
                    std::fs::write(dir.join(file), b"").unwrap();
                }
                let err = load_with(&dir, siwis, 4, no_espeak(), same)
                    .err()
                    .expect("refusé")
                    .to_string();
                assert!(err.contains(missing), "{missing} : {err}");
                std::fs::remove_dir_all(&dir).ok();
            }
        }

        #[test]
        fn two_different_runtimes_are_refused_before_loading() {
            let dir = crate::paths::test_scratch("piper-jamais-rempli");
            let siwis = package("piper_fr_siwis_medium");
            let err = load_with(&dir, siwis, 4, no_espeak(), two_copies)
                .err()
                .expect("refusé")
                .to_string();
            assert!(err.contains("1.31.0") && err.contains("1.28.2"), "{err}");
            assert!(
                !err.contains(".onnx") && !err.contains("tokens"),
                "refusé avant de chercher le modèle : {err}"
            );
        }

        // Les essais sur les vraies voix, sous `DYSFLOW_MODELS/<id>/`, avec
        // le vrai `dysflow-espeak` (`DYSFLOW_ESPEAK`, `DYSFLOW_ESPEAK_DATA`).
        // Aucun son n'est joué : les WAV sont écrits, pour l'écoute.

        const IDS: [&str; 2] = ["piper_fr_siwis_medium", "piper_en_gb_alba_medium"];

        fn real(id: &str) -> PiperEngine {
            let dir = crate::stt::sherpa::sample::model_dir(id);
            let espeak = EspeakProcess::locate().expect("dysflow-espeak construit");
            load(&dir, package(id), 4, espeak).unwrap_or_else(|e| panic!("{id} : {e:#}"))
        }

        fn sentence_of(id: &str) -> &'static str {
            if id.starts_with("piper_en") {
                "Hello, I am reading this text."
            } else {
                "Bonjour, je lis ce texte."
            }
        }

        /// `DYSFLOW_TEST_WAVS` s'il est posé (le dossier de travail des
        /// essais part à la fin du processus), sinon `paths::test_scratch`.
        fn write_wav(name: &str, pcm: &crate::tts::PcmBuffer) -> PathBuf {
            let dir = std::env::var_os("DYSFLOW_TEST_WAVS")
                .map(PathBuf::from)
                .unwrap_or_else(|| crate::paths::test_scratch("piper-ecoute"));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("{name}.wav"));
            std::fs::write(&path, crate::export::wav_bytes(pcm).unwrap()).unwrap();
            path
        }

        /// Ce que Whisper small (`whisper_small_4bit` sous `DYSFLOW_MODELS`,
        /// le dossier du lot) entend dans le son, ramené à 16 kHz, dans la
        /// langue de la voix : une vérification sans oreille que la voix dit
        /// des mots, pas du bruit.
        fn heard(id: &str, pcm: &crate::tts::PcmBuffer) -> String {
            use crate::stt::recognizer::Recognizer;
            use crate::stt::sherpa::whisper::WhisperSherpa;
            let resampler =
                sherpa_onnx::LinearResampler::create(pcm.sample_rate as i32, 16_000).unwrap();
            let samples = resampler.resample(&pcm.samples, true);
            let whisper = WhisperSherpa::new(WhisperSherpa::SMALL, 4);
            whisper
                .load(&crate::stt::sherpa::sample::model_dir("whisper_small_4bit"))
                .unwrap();
            let language = if id.starts_with("piper_en") {
                "en"
            } else {
                "fr"
            };
            let text = whisper
                .transcribe(&samples, language, &Cancel::never())
                .unwrap();
            whisper.release();
            text
        }

        #[test]
        #[ignore = "demande les voix Piper (DYSFLOW_MODELS), dysflow-espeak et la bibliothèque de sherpa-onnx"]
        fn each_voice_reports_its_own_rate() {
            // Les deux voix livrées sont à 22 050 Hz : l'essai ne distingue
            // plus une fréquence lue d'une constante (gilles, à 16 kHz, est
            // retiré, Ruling 10). Il garde que le son rendu porte la
            // fréquence que donne `OfflineTts::sample_rate()`
            // (`PiperEngine::sample_rate`).
            for (id, rate) in [
                ("piper_fr_siwis_medium", 22_050),
                ("piper_en_gb_alba_medium", 22_050),
            ] {
                let engine = real(id);
                println!("{id} : {} Hz", engine.sample_rate());
                assert_eq!(engine.sample_rate(), rate, "{id}");
                let pcm = engine
                    .open_session()
                    .unwrap()
                    .synthesize("Oui.", &TtsParams::default())
                    .unwrap();
                assert_eq!(
                    (pcm.sample_rate, pcm.channels),
                    (engine.sample_rate(), 1),
                    "{id}"
                );
            }
        }

        #[test]
        #[ignore = "demande les voix Piper (DYSFLOW_MODELS), dysflow-espeak et la bibliothèque de sherpa-onnx"]
        fn each_voice_speaks_a_sentence() {
            for id in IDS {
                let engine = real(id);
                assert_eq!(engine.max_sessions(), 1);
                let mut session = engine.open_session().unwrap();
                let text = sentence_of(id);
                // Une première phrase met ONNX Runtime en route.
                session.synthesize(text, &TtsParams::default()).unwrap();
                let start = Instant::now();
                let pcm = session.synthesize(text, &TtsParams::default()).unwrap();
                let compute = start.elapsed().as_secs_f64();
                let seconds = pcm.duration.as_secs_f64();
                assert!(
                    pcm.samples.iter().all(|s| s.is_finite()),
                    "{id} : NaN ou infini"
                );
                assert!(seconds > 0.5, "{id} : {seconds} s");
                let path = write_wav(id, &pcm);
                println!(
                    "{id} : « {text} » {seconds:.2} s de son en {compute:.3} s ({:.3} s de calcul par seconde de son), {} ; Whisper entend « {} »",
                    compute / seconds,
                    path.display(),
                    heard(id, &pcm)
                );
                let silence = session.synthesize("   ", &TtsParams::default()).unwrap();
                assert!(
                    silence.samples.is_empty(),
                    "{id} : rien à dire, rien à jouer"
                );
            }
        }

        /// La ponctuation donne des pauses, pas du bruit : la phrase ponctuée
        /// dure plus que la même sans ponctuation, et ses silences internes
        /// (fenêtres de 10 ms sous -40 dB, par plages d'au moins 50 ms) durent
        /// plus en tout. Mesuré sur siwis : les pauses de VITS sont courtes
        /// (0,05 à 0,16 s chacune) ; la ponctuation allonge surtout les
        /// syllabes qui la précèdent. Whisper dit ce qu'il entend. VITS tire
        /// ses durées au hasard : d'où les médianes de cinq tirages.
        #[test]
        #[ignore = "demande les voix Piper (DYSFLOW_MODELS), dysflow-espeak et la bibliothèque de sherpa-onnx"]
        fn punctuation_gives_pauses() {
            fn inner_silence(pcm: &crate::tts::PcmBuffer) -> f64 {
                let window = pcm.sample_rate as usize / 100;
                let loud: Vec<bool> = pcm
                    .samples
                    .chunks(window)
                    .map(|w| (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt() > 0.01)
                    .collect();
                let first = loud.iter().position(|l| *l).unwrap_or(0);
                let last = loud.iter().rposition(|l| *l).unwrap_or(0);
                let mut total = 0;
                let mut run = 0;
                for l in loud[first..=last].iter().chain([&true]) {
                    if *l {
                        if run >= 5 {
                            total += run;
                        }
                        run = 0;
                    } else {
                        run += 1;
                    }
                }
                total as f64 * 0.01
            }
            for id in IDS {
                let engine = real(id);
                let mut session = engine.open_session().unwrap();
                let (marked, plain) = if id.starts_with("piper_en") {
                    (
                        "Hello. I am reading, slowly, this text; then: the rest!",
                        "Hello I am reading slowly this text then the rest",
                    )
                } else {
                    (
                        "Bonjour. Je lis, lentement, ce texte ; puis : la suite !",
                        "Bonjour je lis lentement ce texte puis la suite",
                    )
                };
                // VITS tire ses durées au hasard (`noise_scale_w`) : cinq
                // tirages de chaque, comparés par leurs médianes.
                let mut draw = |text: &str| -> (Vec<crate::tts::PcmBuffer>, f64, f64) {
                    let mut all: Vec<_> = (0..5)
                        .map(|_| session.synthesize(text, &TtsParams::default()).unwrap())
                        .collect();
                    all.sort_by_key(|pcm| pcm.duration);
                    let mut silences: Vec<f64> = all.iter().map(inner_silence).collect();
                    silences.sort_by(f64::total_cmp);
                    let durations: Vec<String> = all
                        .iter()
                        .map(|pcm| format!("{:.2}", pcm.duration.as_secs_f64()))
                        .collect();
                    println!("{id} « {text} » : {} s", durations.join(" "));
                    let median = all[2].duration.as_secs_f64();
                    (all, median, silences[2])
                };
                let (with, with_median, a) = draw(marked);
                let (without, without_median, b) = draw(plain);
                let path = write_wav(&format!("{id}-ponctuation"), &with[2]);
                write_wav(&format!("{id}-sans-ponctuation"), &without[2]);
                println!(
                    "{id} : médianes ponctuée {with_median:.2} s (silences internes {a:.2} s), sans {without_median:.2} s ({b:.2} s), {} ; Whisper entend « {} »",
                    path.display(),
                    heard(id, &with[2])
                );
                assert!(with_median > without_median, "{id}");
                assert!(a > b, "{id} : {a} s contre {b} s");
            }
        }

        #[test]
        #[ignore = "demande les voix Piper (DYSFLOW_MODELS), dysflow-espeak et la bibliothèque de sherpa-onnx"]
        fn the_model_language_matches_the_pinned_espeak_voice() {
            for (id, voice) in super::ESPEAK_VOICES {
                let engine = real(id);
                println!(
                    "{id} : le modèle dit {:?}, espeak épinglé {voice:?}",
                    engine.model_language()
                );
                assert_eq!(
                    engine.model_language(),
                    voice,
                    "{id} : écart entre le modèle et ESPEAK_VOICES"
                );
            }
        }

        /// Un long paragraphe, et un abandon qui passe à vrai après le
        /// premier rappel de sherpa-onnx : `Err(Cancelled)`. Le temps et le
        /// nombre de consultations disent si sherpa-onnx s'est arrêté en
        /// route ou seulement à la fin (mesuré : à la fin, trois
        /// consultations, une phrase donc un seul rappel).
        #[test]
        #[ignore = "demande les voix Piper (DYSFLOW_MODELS), dysflow-espeak et la bibliothèque de sherpa-onnx"]
        fn a_cancel_stops_the_synthesis() {
            let paragraph = "Le rapport, long de trente-sept pages, est arrivé un mardi matin. \
                Personne ne l'attendait si tôt ; chacun, pourtant, savait ce qu'il dirait. \
                La directrice l'a lu deux fois, puis elle a réuni l'équipe dans la grande salle. \
                Elle a parlé longtemps, sans notes, et sans jamais hausser la voix. \
                À la fin, tout le monde savait ce qu'il restait à faire, et pourquoi.";
            let engine = real("piper_fr_siwis_medium");
            let mut session = engine.open_session().unwrap();
            session.synthesize("Oui.", &TtsParams::default()).unwrap();
            let start = Instant::now();
            let full = session
                .synthesize(paragraph, &TtsParams::default())
                .unwrap();
            let whole = start.elapsed();
            let asked = Arc::new(AtomicUsize::new(0));
            let count = Arc::clone(&asked);
            // 1 : avant de commencer ; 2 : le premier rappel ; ensuite, vrai.
            let cancel = Cancel::when(move || count.fetch_add(1, Ordering::SeqCst) >= 2);
            let start = Instant::now();
            let err = session
                .synthesize_cancellable(paragraph, &[], &TtsParams::default(), &cancel)
                .expect_err("abandonnée");
            let cancelled = start.elapsed();
            println!(
                "paragraphe entier : {:.2} s de son en {whole:?} ; abandonné après le premier rappel : {cancelled:?}, {} consultations",
                full.duration.as_secs_f64(),
                asked.load(Ordering::SeqCst)
            );
            assert!(is_cancelled(&err), "{err}");
        }
    }
}
