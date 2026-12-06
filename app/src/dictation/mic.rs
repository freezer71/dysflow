//! Le micro de la dictée, derrière un trait : le moteur et la pilule ne
//! connaissent que `Microphone`. `SystemMicrophone` (`cpal`, Linux et
//! Windows) n'est jamais appelé par un test ; les essais passent par des
//! doublures.

/// Ce qui peut empêcher d'écouter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicError {
    /// Le système refuse l'accès au micro à l'app.
    Denied,
    /// Aucun micro branché.
    NoDevice,
    /// Toute autre raison, en clair.
    Failed(String),
    /// Le micro s'ouvre mais ne donne que des zéros exacts : coupé par le
    /// système (sous Windows, « Confidentialité › Micro » ou le micro
    /// désactivé) ou par son bouton. Un vrai micro a toujours un bruit de fond.
    Silent,
}

impl MicError {
    /// Le texte à montrer, qui dit quoi faire.
    pub fn message(&self) -> String {
        match self {
            MicError::Denied => dysflow::tr!(
                "Dysflow can't access the microphone: allow it to dictate",
                "Dysflow n'a pas accès au micro : autorisez-le pour dicter"
            )
            .to_string(),
            MicError::NoDevice => {
                dysflow::tr!("No microphone connected", "Aucun micro branché").to_string()
            }
            MicError::Silent if cfg!(windows) => dysflow::tr!(
                "The microphone gives no sound: check that it isn't muted (Windows Settings › Privacy › Microphone, or its own button)",
                "Le micro ne donne aucun son : vérifiez qu'il n'est pas coupé (Paramètres Windows › Confidentialité › Microphone, ou son bouton)"
            )
            .to_string(),
            MicError::Silent => dysflow::tr!(
                "The microphone gives no sound: check that it isn't muted in the system settings or by its own button",
                "Le micro ne donne aucun son : vérifiez qu'il n'est pas coupé dans les réglages du système ou par son bouton"
            )
            .to_string(),
            MicError::Failed(reason) => dysflow::tr!(
                en = "Dictation couldn't start: {}",
                fr = "La dictée n'a pas pu démarrer : {}",
                reason
            ),
        }
    }
}

/// Une écoute en cours : elle s'arrête quand la `Box` est lâchée.
pub trait Capture: Send {}

/// Le rappel qui reçoit le son : du 16 kHz mono.
pub type MicSink = Box<dyn FnMut(&[f32]) + Send>;

/// Le rappel qui reçoit la panne d'un flux qui jouait (micro débranché en
/// pleine dictée), sur le fil du système : il ne doit pas bloquer.
pub type MicErrorSink = Box<dyn Fn(MicError) + Send>;

/// Un micro. `sink` reçoit du 16 kHz mono (le rééchantillonnage est dans
/// l'implémentation), sur le fil de rappel du système : il ne doit pas
/// bloquer. `on_error` reçoit la panne d'un flux déjà ouvert ; l'échec de
/// l'ouverture, lui, revient en `Err`. `device` vide : le micro du système.
///
/// `open` et `devices` peuvent bloquer (le système ouvre l'appareil), et
/// lâcher une `Capture` attend la fin de son fil : jamais sur le fil de
/// l'interface.
pub trait Microphone: Send + Sync {
    fn open(
        &self,
        device: &str,
        sink: MicSink,
        on_error: MicErrorSink,
    ) -> Result<Box<dyn Capture>, MicError>;

    /// Les noms des micros branchés.
    fn devices(&self) -> Vec<String>;
}

/// Le micro choisi s'il est branché, sinon `None` : celui du système.
pub fn choose_device(wanted: &str, available: &[String]) -> Option<String> {
    if wanted.is_empty() {
        return None;
    }
    available
        .iter()
        .find(|name| name.as_str() == wanted)
        .cloned()
}

/// La panne d'un flux qui jouait qui arrête la dictée : seul l'appareil
/// parti (micro débranché) l'est (Ruling 16, I4). Les autres (un trou du
/// pilote, un tampon perdu) ne font que passer : `None`, à journaliser.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn stream_failure(gone: bool) -> Option<MicError> {
    gone.then_some(MicError::NoDevice)
}

/// Classe le texte d'une erreur `cpal`. Sous Windows, un refus dans
/// « Confidentialité › Micro » arrive de WASAPI comme `E_ACCESSDENIED`
/// (`0x80070005`).
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn error_of(text: &str) -> MicError {
    let lower = text.to_ascii_lowercase();
    if lower.contains("0x80070005") || lower.contains("e_accessdenied") {
        MicError::Denied
    } else {
        MicError::Failed(text.to_string())
    }
}

/// Deux secondes de zéros exacts, depuis le début de l'écoute, à 16 kHz.
pub const SILENT_AFTER: u64 = 32_000;

/// Guette un micro muet : `push` rend `true` une seule fois, quand les
/// `SILENT_AFTER` premiers échantillons ne sont que des zéros exacts. Le
/// moindre bruit de fond l'éteint pour toute l'écoute.
#[derive(Debug, Default)]
pub struct SilenceWatch {
    zeros: u64,
    done: bool,
}

impl SilenceWatch {
    pub fn push(&mut self, chunk: &[f32]) -> bool {
        if self.done {
            return false;
        }
        if chunk.iter().any(|&s| s != 0.0) {
            self.done = true;
            return false;
        }
        self.zeros += chunk.len() as u64;
        if self.zeros >= SILENT_AFTER {
            self.done = true;
            return true;
        }
        false
    }
}

/// Ce qu'une écoute a entendu, pour le journal : le nombre d'échantillons
/// (16 kHz), la crête et le niveau moyen en dBFS. Un micro coupé par
/// Windows (« Confidentialité › Micro ») ouvre sans erreur et ne donne que
/// des zéros : cette ligne le montre.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Heard {
    pub samples: u64,
    pub peak: f32,
    pub squares: f64,
}

impl Heard {
    pub fn add(&mut self, chunk: &[f32]) {
        self.samples += chunk.len() as u64;
        for &s in chunk {
            self.peak = self.peak.max(s.abs());
            self.squares += f64::from(s) * f64::from(s);
        }
    }

    pub fn line(&self) -> String {
        let db = |v: f64| {
            if v > 0.0 {
                format!("{:.0} dBFS", 20.0 * v.log10())
            } else {
                "silence total".to_string()
            }
        };
        let rms = if self.samples == 0 {
            0.0
        } else {
            (self.squares / self.samples as f64).sqrt()
        };
        format!(
            "micro : {:.1} s entendues, crête {}, moyenne {}",
            self.samples as f64 / 16_000.0,
            db(f64::from(self.peak)),
            db(rms)
        )
    }
}

/// Le micro du système : `cpal` sous Linux et Windows ; ailleurs, aucun.
pub struct SystemMicrophone;

#[cfg(not(any(target_os = "linux", windows)))]
impl Microphone for SystemMicrophone {
    fn open(
        &self,
        _device: &str,
        _sink: MicSink,
        _on_error: MicErrorSink,
    ) -> Result<Box<dyn Capture>, MicError> {
        Err(MicError::NoDevice)
    }

    fn devices(&self) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(any(target_os = "linux", windows))]
mod system {
    use super::{
        choose_device, error_of, stream_failure, Capture, Heard, MicError, MicErrorSink, MicSink,
        Microphone, SystemMicrophone,
    };
    use crate::dictation::audio::Downsampler;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{SampleFormat, Stream, StreamConfig};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    type Sink = Arc<Mutex<MicSink>>;
    type Errors = Arc<Mutex<MicErrorSink>>;

    /// L'écoute : le flux vit sur son fil, qui le lâche quand `end` se ferme.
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

    impl Microphone for SystemMicrophone {
        fn open(
            &self,
            device: &str,
            sink: MicSink,
            on_error: MicErrorSink,
        ) -> Result<Box<dyn Capture>, MicError> {
            let sink: Sink = Arc::new(Mutex::new(sink));
            let errors: Errors = Arc::new(Mutex::new(on_error));
            let chosen = choose_device(device, &self.devices());
            match listen(chosen.clone(), sink.clone(), errors.clone()) {
                // Le micro choisi échoue : une fois le micro du système.
                Err(_) if chosen.is_some() => listen(None, sink, errors),
                other => other,
            }
        }

        fn devices(&self) -> Vec<String> {
            cpal::default_host()
                .input_devices()
                .map(|all| all.filter_map(|d| d.name().ok()).collect())
                .unwrap_or_default()
        }
    }

    /// Démarre le fil `dysflow-micro` et attend qu'il dise si le flux joue.
    fn listen(
        name: Option<String>,
        sink: Sink,
        errors: Errors,
    ) -> Result<Box<dyn Capture>, MicError> {
        let (end, ended) = mpsc::channel::<()>();
        let (ready, started) = mpsc::channel::<Result<(), MicError>>();
        let thread = std::thread::Builder::new()
            .name("dysflow-micro".into())
            .spawn(move || match start(name, sink, errors) {
                Ok((stream, heard)) => {
                    let _ = ready.send(Ok(()));
                    // Rend la main quand l'écoute est lâchée (le canal se ferme).
                    let _ = ended.recv();
                    drop(stream);
                    if let Ok(heard) = heard.lock() {
                        eprintln!("dysflow: {}", heard.line());
                    }
                }
                Err(e) => {
                    let _ = ready.send(Err(e));
                }
            })
            .map_err(|e| MicError::Failed(e.to_string()))?;
        match started.recv() {
            Ok(Ok(())) => Ok(Box::new(Listening {
                end: Some(end),
                thread: Some(thread),
            })),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(MicError::Failed("dysflow-micro".into())),
        }
    }

    fn start(
        name: Option<String>,
        sink: Sink,
        errors: Errors,
    ) -> Result<(Stream, Arc<Mutex<Heard>>), MicError> {
        let host = cpal::default_host();
        let device = match name {
            Some(wanted) => host
                .input_devices()
                .ok()
                .and_then(|mut all| all.find(|d| d.name().ok().as_deref() == Some(&wanted))),
            None => host.default_input_device(),
        }
        .ok_or(MicError::NoDevice)?;
        let supported = device
            .default_input_config()
            .map_err(|e| error_of(&e.to_string()))?;
        let rate = supported.sample_rate().0;
        let channels = supported.channels();
        // Un appareil qui annonce 0 Hz ou 0 canal : `Downsampler::new(0, _)`
        // bouclerait sans fin.
        if rate == 0 || channels == 0 {
            return Err(MicError::Failed(format!("{rate} Hz, {channels} channels")));
        }
        let format = supported.sample_format();
        eprintln!(
            "dysflow: micro : « {} », {rate} Hz, {channels} canaux, {format:?}",
            device.name().unwrap_or_default()
        );
        let config: StreamConfig = supported.into();
        let heard: Arc<Mutex<Heard>> = Arc::default();
        let counted = Arc::clone(&heard);
        let mut down = Downsampler::new(rate, channels);
        // Le micro parti en pleine dictée : relayé au contrôleur
        // (`Input::MicFailed`), sans quoi la dictée resterait muette. Les
        // autres pannes du flux ne l'arrêtent pas : elles sont journalisées.
        let on_error = move |e: cpal::StreamError| {
            let gone = matches!(e, cpal::StreamError::DeviceNotAvailable);
            match stream_failure(gone) {
                Some(failure) => {
                    if let Ok(errors) = errors.lock() {
                        (*errors)(failure);
                    }
                }
                None => eprintln!(
                    "{}",
                    dysflow::tr!(
                        en = "dysflow: the microphone stream hiccuped ({})",
                        fr = "dysflow : le flux du micro a eu un raté ({})",
                        e
                    )
                ),
            }
        };
        let mut deliver = move |interleaved: &[f32]| {
            let out = down.push(interleaved);
            if out.is_empty() {
                return;
            }
            if let Ok(mut heard) = counted.try_lock() {
                heard.add(&out);
            }
            // Jamais d'attente sur le fil de rappel : un morceau perdu vaut
            // mieux qu'un rappel bloqué.
            if let Ok(mut sink) = sink.try_lock() {
                (*sink)(&out);
            }
        };
        let built = match format {
            SampleFormat::F32 => device.build_input_stream(
                &config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| deliver(data),
                on_error,
                None,
            ),
            SampleFormat::I16 => device.build_input_stream(
                &config,
                move |data: &[i16], _: &cpal::InputCallbackInfo| {
                    let f: Vec<f32> = data.iter().map(|&s| f32::from(s) / 32_768.0).collect();
                    deliver(&f);
                },
                on_error,
                None,
            ),
            SampleFormat::U16 => device.build_input_stream(
                &config,
                move |data: &[u16], _: &cpal::InputCallbackInfo| {
                    let f: Vec<f32> = data
                        .iter()
                        .map(|&s| (f32::from(s) - 32_768.0) / 32_768.0)
                        .collect();
                    deliver(&f);
                },
                on_error,
                None,
            ),
            other => {
                return Err(MicError::Failed(dysflow::tr!(
                    en = "unsupported sound format: {:?}",
                    fr = "format de son non géré : {:?}",
                    other
                )))
            }
        };
        let stream = built.map_err(|e| error_of(&e.to_string()))?;
        stream.play().map_err(|e| error_of(&e.to_string()))?;
        Ok((stream, heard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dysflow::i18n::{with_ui_lang, UiLang};

    #[test]
    fn two_seconds_of_exact_zeros_mean_a_muted_microphone() {
        let mut watch = SilenceWatch::default();
        assert!(!watch.push(&[0.0; 16_000]));
        assert!(watch.push(&[0.0; 16_000]), "deux secondes de zéros");
        assert!(!watch.push(&[0.0; 16_000]), "une seule fois");
        // Le moindre bruit de fond, même très bas : un micro qui marche.
        let mut watch = SilenceWatch::default();
        assert!(!watch.push(&[0.0; 8_000]));
        assert!(!watch.push(&[0.000_03]));
        assert!(
            !watch.push(&[0.0; 64_000]),
            "plus jamais pendant cette écoute"
        );
    }

    #[test]
    fn a_muted_microphone_says_where_to_look() {
        with_ui_lang(UiLang::Fr, || {
            assert!(MicError::Silent
                .message()
                .starts_with("Le micro ne donne aucun son"));
        });
    }

    #[test]
    fn what_was_heard_is_said_in_seconds_and_decibels() {
        let mut heard = Heard::default();
        assert_eq!(
            heard.line(),
            "micro : 0.0 s entendues, crête silence total, moyenne silence total"
        );
        heard.add(&[0.0; 16_000]);
        assert_eq!(
            heard.line(),
            "micro : 1.0 s entendues, crête silence total, moyenne silence total"
        );
        let mut heard = Heard::default();
        heard.add(&[0.5, -0.5, 0.5, -0.5]);
        assert_eq!(
            heard.line(),
            "micro : 0.0 s entendues, crête -6 dBFS, moyenne -6 dBFS"
        );
    }

    #[test]
    fn a_chosen_microphone_is_used_while_it_is_plugged_in() {
        let list = vec!["USB".to_string(), "Intégré".to_string()];
        assert_eq!(choose_device("USB", &list), Some("USB".into()));
        assert_eq!(choose_device("Casque", &list), None);
        assert_eq!(choose_device("", &list), None);
    }

    #[test]
    fn each_microphone_failure_says_what_to_do() {
        with_ui_lang(UiLang::Fr, || {
            assert_eq!(
                MicError::Denied.message(),
                "Dysflow n'a pas accès au micro : autorisez-le pour dicter"
            );
            assert_eq!(MicError::NoDevice.message(), "Aucun micro branché");
            assert_eq!(
                MicError::Failed("x".into()).message(),
                "La dictée n'a pas pu démarrer : x"
            );
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(
                MicError::Denied.message(),
                "Dysflow can't access the microphone: allow it to dictate"
            );
            assert_eq!(MicError::NoDevice.message(), "No microphone connected");
            assert_eq!(
                MicError::Failed("x".into()).message(),
                "Dictation couldn't start: x"
            );
        });
    }

    #[test]
    fn only_a_microphone_gone_while_listening_stops_the_dictation() {
        assert_eq!(stream_failure(true), Some(MicError::NoDevice));
        assert_eq!(stream_failure(false), None, "un raté du pilote passe");
    }

    #[test]
    fn an_access_denied_from_windows_is_a_refusal() {
        assert!(matches!(error_of("… (0x80070005) …"), MicError::Denied));
        assert!(matches!(error_of("… E_ACCESSDENIED …"), MicError::Denied));
        assert!(matches!(error_of("device busy"), MicError::Failed(_)));
    }
}
