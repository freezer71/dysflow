//! Le micro d'essai du bout en bout (`scripts/bout-en-bout-windows.ps1`) :
//! un fichier WAV lu au rythme de la parole, à la place du vrai micro. Il
//! n'existe qu'avec la feature `essai-micro`, que ni `scripts/package.sh` ni
//! la publication n'activent : l'app livrée ne le contient pas.
//!
//! `DYSFLOW_ESSAI_MICRO` désigne le WAV. Chaque écoute donne 300 ms de
//! silence, le fichier ramené à 16 kHz mono par tranches de 20 ms, au
//! rythme réel, puis du silence jusqu'à la fin de l'écoute. Le fichier
//! entièrement donné, une ligne est ajoutée à `DYSFLOW_ESSAI_MICRO_FIN`
//! s'il est posé : le script sait quand appuyer pour finir la dictée.

use super::audio::Downsampler;
use super::mic::{Capture, MicError, MicErrorSink, MicSink, Microphone};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// La variable qui désigne le WAV, et celle du fichier de fin.
pub const WAV_VAR: &str = "DYSFLOW_ESSAI_MICRO";
pub const DONE_VAR: &str = "DYSFLOW_ESSAI_MICRO_FIN";

/// Une tranche : 20 ms à 16 kHz.
const CHUNK: usize = 320;
const CHUNK_TIME: Duration = Duration::from_millis(20);
/// Le silence avant la parole, en tranches (300 ms).
const LEAD_IN: usize = 15;

/// Le micro d'essai : les échantillons du WAV, à 16 kHz mono.
pub struct FileMicrophone {
    samples: Arc<Vec<f32>>,
    done: Option<PathBuf>,
}

impl FileMicrophone {
    /// Lit le WAV (PCM entier ou flottant, toute fréquence, mono ou plus).
    pub fn load(wav: &Path, done: Option<PathBuf>) -> Result<Self, String> {
        Ok(Self {
            samples: Arc::new(read_16k_mono(wav)?),
            done,
        })
    }

    /// Le micro des variables d'environnement, s'il est demandé.
    pub fn from_env() -> Option<Result<Self, String>> {
        let wav = std::env::var_os(WAV_VAR)?;
        let done = std::env::var_os(DONE_VAR).map(PathBuf::from);
        Some(Self::load(Path::new(&wav), done))
    }
}

/// Le WAV, ramené à 16 kHz mono.
pub fn read_16k_mono(wav: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(wav).map_err(|e| format!("{} : {e}", wav.display()))?;
    let spec = reader.spec();
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?,
        hound::SampleFormat::Int => {
            let scale = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<_, _>>()
                .map_err(|e| e.to_string())?
        }
    };
    let mut down = Downsampler::new(spec.sample_rate, spec.channels);
    Ok(down.push(&interleaved))
}

/// Une écoute : son fil s'arrête quand `end` se ferme.
struct Listening {
    end: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Capture for Listening {}

impl Drop for Listening {
    fn drop(&mut self) {
        drop(self.end.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Microphone for FileMicrophone {
    fn open(
        &self,
        _device: &str,
        mut sink: MicSink,
        _on_error: MicErrorSink,
    ) -> Result<Box<dyn Capture>, MicError> {
        let (end, stop) = mpsc::channel::<()>();
        let samples = Arc::clone(&self.samples);
        let done = self.done.clone();
        let thread = std::thread::Builder::new()
            .name("dysflow-micro-essai".into())
            .spawn(move || {
                let silence = [0.0_f32; CHUNK];
                let speech = samples.chunks(CHUNK);
                let lead = std::iter::repeat_n(&silence[..], LEAD_IN);
                let mut chunks = lead.chain(speech).peekable();
                let mut said = false;
                let mut next = Instant::now();
                loop {
                    let chunk = chunks.next().unwrap_or(&silence[..]);
                    sink(chunk);
                    if !said && chunks.peek().is_none() {
                        said = true;
                        if let Some(path) = &done {
                            mark_done(path);
                        }
                    }
                    next += CHUNK_TIME;
                    let wait = next.saturating_duration_since(Instant::now());
                    match stop.recv_timeout(wait) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => break,
                    }
                }
            })
            .map_err(|e| MicError::Failed(e.to_string()))?;
        Ok(Box::new(Listening {
            end: Some(end),
            thread: Some(thread),
        }))
    }

    fn devices(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Une ligne de plus dans le fichier de fin : une par fichier donné.
fn mark_done(path: &Path) {
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| writeln!(f, "fin"));
    if let Err(why) = written {
        eprintln!("dysflow: micro d'essai : {} ({why})", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("dysflow-essai-micro-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..frames * usize::from(channels) {
            w.write_sample(if i % 2 == 0 { 16_384_i16 } else { -16_384 })
                .unwrap();
        }
        w.finalize().unwrap();
    }

    #[test]
    fn a_wav_is_read_at_16_khz_mono() {
        let dir = scratch("lecture");
        let mono = dir.join("mono.wav");
        write_wav(&mono, 16_000, 1, 1600);
        let samples = read_16k_mono(&mono).unwrap();
        assert_eq!(samples.len(), 1600);
        assert_eq!(samples[0], 0.5);
        assert_eq!(samples[1], -0.5);
        let stereo = dir.join("stereo.wav");
        write_wav(&stereo, 48_000, 2, 4800);
        let samples = read_16k_mono(&stereo).unwrap();
        // 0,1 s à 48 kHz : environ 1 600 échantillons à 16 kHz.
        assert!((1500..=1600).contains(&samples.len()), "{}", samples.len());
        assert!(read_16k_mono(&dir.join("absent.wav")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_file_comes_after_a_silence_then_silence_until_the_end() {
        let dir = scratch("ecoute");
        let wav = dir.join("voix.wav");
        let done = dir.join("fin.txt");
        write_wav(&wav, 16_000, 1, 1000);
        let mic = FileMicrophone::load(&wav, Some(done.clone())).unwrap();
        let heard: Arc<Mutex<Vec<f32>>> = Arc::default();
        let into = Arc::clone(&heard);
        let capture = mic
            .open(
                "",
                Box::new(move |s| into.lock().unwrap().extend_from_slice(s)),
                Box::new(|_| {}),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done.exists() {
            assert!(Instant::now() < deadline, "le fichier de fin n'arrive pas");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(100));
        let stopped = Instant::now();
        drop(capture);
        assert!(
            stopped.elapsed() < Duration::from_millis(200),
            "l'écoute s'arrête vite"
        );
        let heard = heard.lock().unwrap().clone();
        let lead = LEAD_IN * CHUNK;
        assert!(
            heard[..lead].iter().all(|&s| s == 0.0),
            "le silence d'abord"
        );
        assert_eq!(heard[lead], 0.5);
        assert_eq!(heard[lead + 999], -0.5);
        assert!(heard.len() > lead + 1000, "puis du silence");
        assert!(heard[lead + 1000..].iter().all(|&s| s == 0.0));
        assert_eq!(std::fs::read_to_string(&done).unwrap(), "fin\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
