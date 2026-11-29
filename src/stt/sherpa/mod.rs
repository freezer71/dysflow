//! sherpa-onnx au terminal, sur le même ONNX Runtime que Kokoro.
//!
//! La bibliothèque C de sherpa-onnx est liée dynamiquement (feature `shared`)
//! et charge `libonnxruntime` par son nom, à côté d'elle : le fichier livré à
//! côté du binaire, celui que `tts::kokoro::onnx` charge aussi. Une seule copie
//! d'ONNX Runtime dans le processus ; `examples/ort_single_copy.rs` le vérifie
//! (lot 1 de la spec des moteurs).

pub mod canary;
pub mod parakeet;
pub mod vad;
pub mod whisper;

use crate::stt::segmenter::Segmenter;
use crate::tts::kokoro::onnx;
use anyhow::{anyhow, bail, Context, Result};
use std::path::Path;
use std::sync::OnceLock;

/// Fréquence attendue par Silero VAD et Parakeet.
pub const VAD_SAMPLE_RATE: u32 = 16_000;

/// La version d'ONNX Runtime que sherpa-onnx utilise réellement : sa
/// bibliothèque C la demande à l'`OrtGetApiBase` auquel elle est liée (la
/// copie statique qu'elle embarque, ou la bibliothèque partagée qu'elle
/// charge), pas une constante de compilation.
pub fn onnxruntime_version() -> Result<String> {
    let version = sherpa_onnx::onnxruntime_version().trim().to_string();
    if version.is_empty() {
        bail!(crate::tr!(
            "sherpa-onnx gives no ONNX Runtime version",
            "sherpa-onnx ne donne aucune version d'ONNX Runtime"
        ));
    }
    Ok(version)
}

/// Refuse deux copies d'ONNX Runtime de versions différentes : celle que
/// charge Kokoro et celle que sherpa-onnx utilise.
pub fn check_same_runtime(kokoro: &str, sherpa: &str) -> Result<()> {
    anyhow::ensure!(
        kokoro == sherpa,
        crate::tr!(
            en = "two ONNX Runtime copies: {kokoro} (voice) and {sherpa} (dictation)",
            fr = "deux copies d'ONNX Runtime : {kokoro} (voix) et {sherpa} (dictée)"
        )
    );
    Ok(())
}

/// La version d'ONNX Runtime que Kokoro et sherpa-onnx partagent, vérifiée
/// une fois par processus (`check_same_runtime`) : la réponse, bonne ou non,
/// est gardée. Appelée avant le premier chargement de chaque modèle sherpa
/// (`ParakeetSherpa`, `SileroDetector`) ; la porte (`ort_single_copy`) la
/// réutilise pour son point 3. Vérifiée, l'environnement ONNX Runtime du
/// processus est créé télémétrie coupée (`onnx::environment`), avant celui de
/// sherpa-onnx, qui le reprend.
pub fn same_runtime() -> Result<String> {
    static CHECKED: OnceLock<Result<String, String>> = OnceLock::new();
    checked_once(&CHECKED, || {
        let library = onnx::library_path()?;
        let kokoro = onnx::version_of(&library)?;
        check_same_runtime(&kokoro, &onnxruntime_version()?)?;
        onnx::environment(&library)?;
        Ok(kokoro)
    })
}

/// `probe` lancée une fois pour `cell`, sa réponse rendue ensuite telle
/// quelle.
fn checked_once(
    cell: &OnceLock<Result<String, String>>,
    probe: impl FnOnce() -> Result<String>,
) -> Result<String> {
    cell.get_or_init(|| probe().map_err(|e| format!("{e:#}")))
        .clone()
        .map_err(|e| anyhow!(e))
}

/// Le chemin d'un fichier de modèle, en UTF-8 pour la bibliothèque C (qui le
/// reçoit ainsi sur tous les systèmes). Absent : l'erreur nomme le fichier.
pub(crate) fn model_file(path: &Path) -> Result<String> {
    anyhow::ensure!(
        path.is_file(),
        crate::tr!(
            en = "model file missing: {}",
            fr = "fichier du modèle absent : {}",
            path.display()
        )
    );
    path.to_str().map(str::to_string).with_context(|| {
        crate::tr!(
            en = "model path is not UTF-8: {}",
            fr = "chemin du modèle hors UTF-8 : {}",
            path.display()
        )
    })
}

/// Le nombre d'énoncés que la dictée trouve dans `samples` (mono, 16 kHz,
/// entre -1 et 1) : Silero VAD (`SileroDetector`) trame par trame, découpé
/// par `Segmenter`, comme une dictée.
pub fn vad_smoke(model: &Path, samples: &[f32]) -> Result<usize> {
    let mut segmenter = Segmenter::new(Box::new(vad::SileroDetector::new(model)?));
    let mut segments = segmenter.push(samples)?.len();
    segments += usize::from(segmenter.finish()?.is_some());
    Ok(segments)
}

/// Ce que les essais sur vrai modèle partagent : le dossier d'un modèle sous
/// `DYSFLOW_MODELS`, et l'échantillon français du dépôt de Parakeet.
#[cfg(test)]
pub(crate) mod sample {
    use super::VAD_SAMPLE_RATE;
    use std::path::PathBuf;

    /// Le texte que le banc du spike (`bench`, sherpa-onnx 2.0.2, 4 fils,
    /// lecture d'un bloc) rend pour `test_wavs/fr.wav` du dépôt du paquet. Le
    /// banc passe l'audio pour du 16 kHz sans le rééchantillonner ; ramené à
    /// 16 kHz, l'audio donne le même texte.
    pub const FRENCH_SAMPLE: &str =
        "Ne vous demandez pas ce que votre pays peut faire pour vous. Demandez-vous plutôt ce que vous pouvez faire pour lui.";

    /// `DYSFLOW_MODELS/<folder>`. Sans la variable, l'essai échoue (jamais à
    /// vide).
    pub fn model_dir(folder: &str) -> PathBuf {
        let models =
            std::env::var_os("DYSFLOW_MODELS").expect("DYSFLOW_MODELS : le dossier des modèles");
        PathBuf::from(models).join(folder)
    }

    /// `DYSFLOW_MODELS/parakeet_tdt_v3_int8/test_wavs/fr.wav`, ramené à
    /// 16 kHz. Sans le fichier, l'essai échoue.
    pub fn french() -> Vec<f32> {
        let dir = model_dir("parakeet_tdt_v3_int8");
        let wav = dir.join("test_wavs").join("fr.wav");
        assert!(
            wav.is_file(),
            "pas de test_wavs/fr.wav dans {}",
            dir.display()
        );
        let wave = sherpa_onnx::Wave::read(wav.to_str().unwrap()).expect("fr.wav illisible");
        // Le fichier du dépôt est à 22,05 kHz : ramené aux 16 kHz que
        // `Recognizer` demande, comme sherpa-onnx le ferait lui-même.
        assert_eq!(wave.sample_rate(), 22_050);
        let resampler =
            sherpa_onnx::LinearResampler::create(wave.sample_rate(), VAD_SAMPLE_RATE as i32)
                .unwrap();
        resampler.resample(wave.samples(), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_runtime_passes() {
        assert!(check_same_runtime("1.31.0", "1.31.0").is_ok());
    }

    #[test]
    fn the_runtime_is_checked_once_and_the_answer_kept() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cell = OnceLock::new();
        let calls = AtomicUsize::new(0);
        let probe = || {
            calls.fetch_add(1, Ordering::SeqCst);
            check_same_runtime("1.31.0", "1.28.2").map(|()| String::new())
        };
        let first = checked_once(&cell, probe).unwrap_err().to_string();
        let again = checked_once(&cell, probe).unwrap_err().to_string();
        assert_eq!(first, again);
        assert!(first.contains("1.28.2"), "{first}");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "une seule vérification par processus"
        );
        let fine = OnceLock::new();
        assert_eq!(
            checked_once(&fine, || Ok("1.31.0".to_string())).unwrap(),
            "1.31.0"
        );
    }

    #[test]
    fn two_runtimes_are_refused_with_both_versions_named() {
        let err = check_same_runtime("1.31.0", "1.28.2")
            .unwrap_err()
            .to_string();
        assert!(err.contains("1.31.0") && err.contains("1.28.2"), "{err}");
    }
}
