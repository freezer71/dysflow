//! Lecteur Dysflow en interface graphique (GPUI).

pub mod autostart;
pub mod capture;
pub mod contents;
pub mod desktop;
pub mod dictation;
pub mod editor;
pub mod fonts;
pub mod frame;
pub mod help;
pub mod hotkey;
pub mod inputs;
pub mod instance;
pub mod journal;
pub mod keymap;
pub mod kit;
pub mod launch;
pub mod layout;
pub mod motion;
pub mod presence;
pub mod reading;
pub mod search;
pub mod session;
pub mod settings;
pub mod shell;
pub mod startup;
pub mod theme;
pub mod timeline;
pub mod transport;
pub mod tray;
pub mod window;

use std::borrow::Cow;
use std::io::Write;
use std::sync::Arc;

use dysflow::config::{Config, Theme};
use dysflow::reader::build::app_reader;
use dysflow::reader::handle::ReaderHandle;
use gpui::{App, AssetSource, SharedString};

use crate::instance::protocol::Order;
use crate::instance::{Claim, Primary, Secondary, ANSWER_WAIT, SEND_TIMEOUT};
use crate::launch::{Election, Launch, Mode};
use crate::session::Session;
use crate::shell::ShellInput;

// Les icônes de la barre qui ne sont pas dans le jeu par défaut de
// gpui-component (`FolderOpen` et `Settings` y sont déjà). Le transport,
// lui, a ses symboles pleins (`OWN_ICONS`).
gpui_kit_assets::icon_assets!(
    ExtraIcons,
    [
        Volume2,
        VolumeX,
        Headphones,
        Cast,
        ClipboardPaste,
        CircleQuestionMark,
        List,
        Pencil,
        Monitor,
        Download,
        // La barre latérale et les jauges des réglages.
        Command,
        Hand,
        Power,
        Zap,
        Crosshair,
        // La pilule de la dictée : le curseur de texte, le sablier du
        // chargement, la croix.
        TextCursor,
        Hourglass,
        X
    ]
);

/// Un dessin de `app/assets/icons`, embarqué sous son chemin d'icône.
macro_rules! own_icon {
    ($name:literal) => {
        (
            concat!("icons/", $name, ".svg"),
            include_bytes!(concat!("../assets/icons/", $name, ".svg")),
        )
    };
}

/// Un logo d'éditeur de `app/assets/logos`, embarqué sous `logos/logo-<nom>.svg`.
macro_rules! own_logo {
    ($name:literal) => {
        (
            concat!("logos/logo-", $name, ".svg"),
            include_bytes!(concat!("../assets/logos/logo-", $name, ".svg")),
        )
    };
}

/// Les dessins propres à l'app (`app/assets/icons`), embarqués : la marque
/// de Dysflow, et les symboles du lecteur Mac (SF Symbols) redessinés à
/// leurs mesures, en une encre que GPUI teinte. Le transport, l'en-tête et
/// la barre s'en servent ; les réglages gardent les icônes Lucide.
const OWN_ICONS: &[(&str, &[u8])] = &[
    own_icon!("dysflow-mark"),
    own_icon!("dysflow-mark-small"),
    own_icon!("play-fill"),
    own_icon!("pause-fill"),
    own_icon!("backward-end-fill"),
    own_icon!("forward-end-fill"),
    own_icon!("doc-on-clipboard"),
    own_icon!("list-bullet"),
    own_icon!("magnifyingglass"),
    own_icon!("pencil"),
    own_icon!("gearshape"),
    own_icon!("minus"),
    own_icon!("xmark"),
    own_icon!("speaker-wave-0"),
    own_icon!("speaker-wave-1"),
    own_icon!("speaker-wave-2"),
    own_icon!("speaker-wave-3"),
    own_icon!("speaker-slash"),
    own_icon!("airplay-audio"),
    own_icon!("headphones"),
    own_icon!("arrow-down-right-and-arrow-up-left"),
    // Les contrôles du Mac redessinés pour les réglages : la double flèche
    // d'un menu local, les flèches du compteur, les ronds de la table des
    // modèles, la croix pleine.
    own_icon!("chevron-up-down"),
    own_icon!("stepper-up"),
    own_icon!("stepper-down"),
    own_icon!("xmark-circle-fill"),
    own_icon!("largecircle-fill-circle"),
    own_icon!("circle"),
    own_icon!("arrow-down-circle"),
    // Les logos des éditeurs de modèles (`app/assets/logos`, voir NOTICE),
    // ceux de l'app Mac sans modification.
    own_logo!("apple"),
    own_logo!("cohere"),
    own_logo!("mistral"),
    own_logo!("nvidia"),
    own_logo!("openai"),
    own_logo!("qwen"),
];

/// Les icônes de l'app : celles de gpui-component, celles de la barre, et
/// les siennes. Publique pour les essais qui rendent la fenêtre en image
/// (`tests/captures.rs`) : sans elles, aucune icône ne se dessine.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OWN_ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        // `ExtraIcons` d'abord : `gpui_kit_assets::Assets` répond d'une
        // erreur, et non de `None`, pour un chemin qu'il n'a pas.
        match ExtraIcons.load(path)? {
            Some(found) => Ok(Some(found)),
            None => gpui_kit_assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut all = gpui_kit_assets::Assets.list(path)?;
        all.extend(ExtraIcons.list(path)?);
        all.extend(
            OWN_ICONS
                .iter()
                .map(|(name, _)| *name)
                .filter(|name| name.starts_with(path))
                .map(SharedString::from),
        );
        Ok(all)
    }
}

/// Ce que l'app pose avant sa première fenêtre : gpui-component, les
/// polices embarquées (`fonts::register`), puis le thème choisi.
pub fn init(cx: &mut App, theme: Theme) {
    gpui_component::init(cx);
    fonts::register(cx);
    theme::install(theme, cx);
}

/// À la sortie de l'app, la position de lecture s'écrit explicitement
/// (`Session::remember_position`, donc `Reader::close`) : le fil du lecteur
/// ne s'arrête pas de lui-même avant que le processus ne sorte. La requête
/// part aussitôt ; sa réponse s'attend sur l'exécuteur d'arrière-plan, et
/// GPUI n'attend ce futur que `gpui::SHUTDOWN_TIMEOUT` (200 ms) au plus :
/// le fil de l'interface n'est jamais bloqué plus longtemps.
pub fn remember_position_on_quit(session: Arc<Session>, cx: &mut App) {
    cx.on_app_quit(move |cx| {
        let reply = session.remember_position();
        let written = cx.background_executor().spawn(async move {
            let _ = reply.wait();
        });
        written
    })
    .detach();
}

/// Aucune fenêtre ne s'ouvre : `startup::no_window` (le message sur la
/// sortie d'erreur), la boîte du système sous Windows
/// (`startup::system_alert`), puis la sortie avec le code 1.
fn exit_without_window(err: &str) -> ! {
    let code = startup::no_window(err, &mut std::io::stderr());
    startup::system_alert(&startup::no_gpu_message(err));
    std::process::exit(code)
}

/// Le message d'une seconde instance, ou d'un lancement qui s'arrête : sur
/// la sortie d'erreur et, sous Windows sans console, dans une boîte du
/// système ; puis la sortie avec `code`.
fn finish(code: i32, message: Option<String>) -> ! {
    if let Some(message) = message {
        let _ = writeln!(std::io::stderr(), "{message}");
        startup::system_alert(&message);
    }
    std::process::exit(code)
}

/// L'élection de l'instance unique, sous Linux et Windows seulement (le Mac
/// n'en a pas : son app reste celle d'aujourd'hui). Impossible (pas de
/// dossier, socket refusée…) : une ligne sur la sortie d'erreur, et l'app
/// tourne sans instance unique.
fn elect() -> Election<Primary, Secondary> {
    if !cfg!(any(target_os = "linux", windows)) {
        return Election::Alone;
    }
    let claimed = match instance::Endpoint::for_user() {
        Some(endpoint) => instance::claim(&endpoint),
        None => Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            dysflow::tr!(
                "no folder for the instance",
                "aucun dossier pour l'instance"
            ),
        )),
    };
    match claimed {
        Ok(Claim::Primary(primary)) => Election::Primary(primary),
        Ok(Claim::Secondary(secondary)) => Election::Secondary(secondary),
        Err(err) => {
            let _ = writeln!(
                std::io::stderr(),
                "{}",
                dysflow::tr!(
                    en = "dysflow: no single instance ({}): this launch runs on its own",
                    fr = "dysflow : pas d'instance unique ({}) : ce lancement tourne seul",
                    err
                )
            );
            Election::Alone
        }
    }
}

/// Démarre l'app selon `launch`.
///
/// Sous Linux et Windows, une seule app tourne par utilisateur : un second
/// lancement passe son ordre (ramener le lecteur, ouvrir un fichier, dicter)
/// à la première et sort avec le code d'`launch::outcome`. La première
/// répond aux ordres dès son élection, avant même GPUI : un ordre arrivé
/// pendant le démarrage attend (`instance::ANSWER_WAIT` au plus) que l'app
/// soit prête ; au-delà, l'ordre est accepté et s'exécutera. L'icône de la
/// zone de notification démarre ensuite, et `AppShell` décide de la vie de
/// l'app (`Presence`) : le lecteur fermé, l'app reste tant que l'icône est là. `--en-fond` démarre sans fenêtre.
///
/// Sur le Mac, ni instance unique ni icône (`TrayStatus::Unsupported`) :
/// le lecteur s'ouvre, et le fermer quitte, comme avant.
///
/// À l'ouverture du lecteur, l'installation de la voix est demandée au cœur
/// (`startup::first_launch`) : la voix de repli lit en attendant. Sans
/// fenêtre possible (pas de GPU, pas d'écran) : `startup::no_gpu_message`
/// sur la sortie d'erreur (et, sous Windows, sans console, dans une boîte du
/// système), et le code de sortie 1.
/// Le micro de l'app : celui du système, ou, dans un build d'essai
/// (feature `essai-micro`) lancé avec `DYSFLOW_ESSAI_MICRO`, un WAV.
fn microphone() -> Arc<dyn dictation::mic::Microphone> {
    #[cfg(feature = "essai-micro")]
    match dictation::essai_micro::FileMicrophone::from_env() {
        Some(Ok(mic)) => {
            eprintln!("dysflow: micro d'essai : le WAV de DYSFLOW_ESSAI_MICRO");
            return Arc::new(mic);
        }
        Some(Err(why)) => eprintln!("dysflow: micro d'essai refusé : {why}"),
        None => {}
    }
    Arc::new(dictation::mic::SystemMicrophone)
}

pub fn run(launch: Launch) {
    // Avant tout, avant le moindre fil : ONNX Runtime lit cette variable à
    // son premier environnement (voir `tts::kokoro::onnx::NO_TELEMETRY`).
    // Édition 2021 : `set_var` n'est pas `unsafe`, mais n'est sûr que sans
    // autre fil qui lirait l'environnement. Ici aucun n'existe encore : ni
    // celui de l'instance (`Primary::serve`, plus bas), ni le fil du lecteur
    // (`ReaderHandle::spawn`), ni ceux de GPUI (`application()`), ni ceux
    // d'un téléchargement.
    std::env::set_var("ORT_DISABLE_TELEMETRY", "1");
    // La configuration se lit avant l'élection (Ruling 32) : les messages
    // d'une seconde instance sortent ainsi dans la langue choisie par
    // l'utilisateur, et non dans celle du système. Un petit fichier lu sans
    // fil ni écriture ; la même lecture sert ensuite au thème et au lecteur.
    let loaded = Config::load();
    dysflow::i18n::set_ui_lang(settings::ui_lang_for(&loaded.0.app.ui_language));
    let primary = match launch::start(&launch, elect()) {
        launch::Start::Run(primary) => primary,
        launch::Start::Send(secondary, order) => {
            let (code, message) = launch::outcome(secondary.send(&order, SEND_TIMEOUT));
            finish(code, message)
        }
        launch::Start::Exit(code, message) => finish(code, message),
    };
    // L'instance qui garde l'app : sous Windows, sans console, ses messages
    // vont au journal (`journal`).
    journal::install();
    // Les ordres et les événements de l'icône, des autres fils vers GPUI. Le
    // canal existe avant GPUI : un ordre reçu pendant le démarrage y attend.
    let (inputs, received) = async_channel::unbounded::<ShellInput>();
    if let Some(primary) = primary {
        let inputs = inputs.clone();
        let served = primary.serve(move |order| shell::relay(order, &inputs, ANSWER_WAIT));
        if let Err(err) = served {
            let _ = writeln!(
                std::io::stderr(),
                "{}",
                dysflow::tr!(
                    en = "dysflow: the instance cannot listen ({})",
                    fr = "dysflow : l'instance ne peut pas écouter ({})",
                    err
                )
            );
        }
    }
    // Le thème se lit avant la fenêtre : elle s'ouvre directement dans le
    // bon, sans changer sous les yeux. Le lecteur reçoit la même lecture.
    let theme = loaded.0.app.theme;
    let keep_voice_minutes = loaded.0.app.keep_voice_minutes;
    // Le moteur de la dictée (Linux et Windows), sur le modèle de la config :
    // la dictée le lit, la section Dictée le change (« Utiliser »).
    let dictation_engine: Arc<dyn dictation::engine::DictationEngine> = {
        use dictation::engine::DictationEngine as _;
        let engine = dictation::engine::CoreEngine::new(keep_voice_minutes);
        engine.set_model(dictation::engine::chosen_dictation(&loaded.0.app).id);
        Arc::new(engine)
    };
    // `AppCompute::default()` : Kokoro MLX en Rust avec la feature `mlx`
    // (Mac), Kokoro ONNX avec `onnx`, sinon la voix du système seule.
    let session = Arc::new(Session::new(ReaderHandle::spawn(move || {
        app_reader(loaded, dysflow::tts::AppCompute::default())
    })));
    // GPUI panique quand il ne peut pas démarrer (Windows sans DirectX,
    // Linux dont le serveur d'affichage est injoignable), avant le rappel
    // ci-dessous : le crochet le dit dans les deux langues, puis la panique
    // suit son cours (release : `panic = "abort"`, le processus s'arrête
    // sur un abort, pas avec le code 1).
    startup::install_startup_hook(|message| {
        let _ = writeln!(std::io::stderr(), "{message}");
        startup::system_alert(message);
    });
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            // GPUI a démarré : les paniques suivantes ne parlent plus de GPU.
            startup::remove_startup_hook();
            // Linux sans serveur d'affichage : GPUI démarre « sans tête » et
            // ouvrirait une fenêtre invisible, l'app tournerait sans que
            // personne ne la voie.
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if cx.compositor_name() == "headless" {
                exit_without_window(dysflow::tr!(
                    "no display server: WAYLAND_DISPLAY and DISPLAY are unset",
                    "aucun serveur d'affichage : WAYLAND_DISPLAY et DISPLAY sont absents"
                ));
            }
            init(cx, theme);
            // Les réglages d'accessibilité du système, ici et pas dans
            // `init` : les essais appellent `init` et ne lisent jamais les
            // vrais réglages.
            desktop::install_platform(cx);
            remember_position_on_quit(Arc::clone(&session), cx);
            let events: tray::TrayEvents = {
                let inputs = inputs.clone();
                Arc::new(move |event| {
                    // L'app partie, l'événement n'a plus de destinataire.
                    let _ = inputs.try_send(ShellInput::Tray(event));
                })
            };
            // Le seul émetteur restant est chez l'instance et l'icône : sans
            // elles (le Mac), le canal se ferme et sa lecture s'arrête.
            drop(inputs);
            let (handle, status) = tray::start(tray::menu(false, false), events);
            let session = Arc::clone(&session);
            let page_engine = Arc::clone(&dictation_engine);
            shell::wire(
                Arc::clone(&session),
                handle,
                status,
                autostart::for_this_system(),
                received,
                move |main, cx| {
                    // Seulement une fois le lecteur là : sans lui, télécharger
                    // un modèle de voix ne servirait à rien.
                    let reply = startup::first_launch(&session);
                    main.update(cx, |m, cx| {
                        m.watch_voice_setup(reply, cx);
                        // Les vraies sorties audio : ici seulement, les essais
                        // n'en énumèrent jamais.
                        // Les vrais micros, et le vrai moteur, pour la section
                        // Dictée.
                        m.settings().clone().update(cx, |page, _| {
                            page.set_microphone_source(microphone());
                            page.set_dictation_engine(Arc::clone(&page_engine));
                        });
                        // Sous Wayland, le presse-papiers par data-control
                        // d'abord, sans focus ; sinon (ou une image) celui
                        // du cœur.
                        #[cfg(target_os = "linux")]
                        if !hotkey::service::x11_session() {
                            m.set_clipboard(|| match capture::linux::clipboard_text() {
                                Some(text) => Ok(text),
                                None => dysflow::source::clipboard().map_err(|e| format!("{e:#}")),
                            });
                        }
                        m.bar().clone().update(cx, |bar, cx| {
                            bar.set_output_source(
                                Arc::new(dysflow::audio::player::output_devices),
                                cx,
                            )
                        });
                    });
                },
                cx,
            );
            let shell = cx.global::<shell::Shell>().0.clone();
            shell.update(cx, |shell, cx| {
                // La vraie dictée (le modèle choisi, par le cœur ; le micro
                // de cpal, la pilule de ce système) : ici seulement, sous
                // Linux et Windows ; les essais passent des doublures. Avant tout
                // ordre : un `--dicter` au lancement trouve la dictée prête.
                if cfg!(any(target_os = "linux", windows)) {
                    shell.start_dictation(
                        Arc::clone(&dictation_engine),
                        microphone(),
                        dictation::controller::for_this_system(),
                        cx,
                    );
                }
                // Les trois raccourcis globaux (dicter, lire la sélection,
                // afficher ou masquer le lecteur), par le portail du bureau
                // ou la prise directe de Windows et de X11 : ici seulement,
                // les essais passent des doublures ; le Mac ne change pas.
                // Sans la feature `dictation` (un build sans moteur), rien
                // n'est pris ni écrit dans la config : aucune des trois
                // combinaisons volée, pas de fenêtre du bureau consommée
                // pour rien.
                #[cfg(any(target_os = "linux", windows))]
                if cfg!(feature = "dictation") {
                    shell.start_shortcut(
                        hotkey::service::system_grabber(),
                        hotkey::service::system_portal(),
                        cx,
                    );
                }
                // Sans sélection, le raccourci ne lit pas un presse-papiers
                // marqué secret (un gestionnaire de mots de passe). Ici
                // seulement : les essais ne touchent pas au vrai.
                #[cfg(any(target_os = "linux", windows))]
                shell.set_clipboard_secret(capture::system_clipboard_is_secret);
                // Hyprland ignore la réduction : « Afficher / masquer le
                // lecteur » n'y fait qu'afficher.
                #[cfg(target_os = "linux")]
                shell.set_can_minimize(crate::shell::can_minimize(|name| std::env::var_os(name)));
                // « Lire la sélection » sous Windows : UI Automation d'abord,
                // Ctrl+C simulé en repli. Ici seulement : les essais passent
                // des doublures.
                #[cfg(windows)]
                shell.set_capture(Arc::new(capture::CaptureChain::new(vec![
                    Arc::new(capture::windows_uia::Uia),
                    Arc::new(capture::windows_copy::CtrlC),
                ])));
                // « Lire la sélection » sous Linux : la primaire par X11,
                // par data-control (Wayland qui l'offre), sinon une fois le
                // lecteur devant (GNOME). data-control se sonde sur
                // l'exécuteur de fond, jamais ici, par une connexion aussitôt
                // refermée ; un `--lire` au lancement attend ce choix.
                #[cfg(target_os = "linux")]
                {
                    let x11 = hotkey::service::x11_session();
                    let read_at_launch = matches!(launch.mode, Mode::ReadSelection);
                    cx.spawn(async move |this, cx| {
                        let data_control = !x11
                            && cx
                                .background_executor()
                                .spawn(async { capture::linux::probe_data_control() })
                                .await;
                        let _ = this.update(cx, |shell, cx| {
                            match capture::linux::linux_capture(x11, data_control) {
                                capture::linux::LinuxCapture::Direct(chain) => {
                                    shell.set_capture(Arc::new(chain))
                                }
                                capture::linux::LinuxCapture::AfterFocus => {
                                    shell.set_after_focus(true)
                                }
                            }
                            if read_at_launch {
                                let answer = shell.order(Order::ReadSelection, cx);
                                if let (_, Some(message)) = launch::outcome(Ok(answer)) {
                                    let _ = writeln!(std::io::stderr(), "{message}");
                                }
                            }
                        });
                    })
                    .detach();
                }
                match launch.mode {
                    Mode::Window => {
                        // Ici, l'échec de la fenêtre est une erreur rendue :
                        // Metal (« accessing a compatible Metal device »),
                        // wgpu sous Linux, Windows démarré sans tête (par
                        // SSH : « cannot open windows while headless »).
                        // L'absence de DirectX, elle, est une panique au
                        // démarrage (crochet plus haut). `cx.quit()` ne
                        // rendrait pas de code 1 (sous macOS, `terminate:`
                        // sort avec 0) : on sort ici, l'icône retirée
                        // d'abord (`process::exit` ne passe pas par
                        // `on_app_quit`).
                        if let Err(err) = shell.show_reader(launch.path.clone(), cx) {
                            shell.remove_icon();
                            exit_without_window(&err);
                        }
                    }
                    // Sans fenêtre : l'icône seule, si elle vient.
                    Mode::Background => {}
                    Mode::Dictate => {
                        if let (_, Some(message)) =
                            launch::outcome(Ok(shell.order(Order::Dictate, cx)))
                        {
                            let _ = writeln!(std::io::stderr(), "{message}");
                        }
                    }
                    // Sous Linux, après le choix de la capture (plus haut).
                    Mode::ReadSelection if cfg!(target_os = "linux") => {}
                    Mode::ReadSelection | Mode::ToggleReader => {
                        let order = launch.order().expect("ces modes ont un ordre");
                        if let (_, Some(message)) = launch::outcome(Ok(shell.order(order, cx))) {
                            let _ = writeln!(std::io::stderr(), "{message}");
                        }
                    }
                    // `launch::start` sort avant GPUI : rien à annuler.
                    Mode::CancelDictation => {}
                }
                // La règle de présence, une première fois : sans elle,
                // l'attente de l'hôte de l'icône (`Starting`) n'aurait aucun
                // minuteur, et le Mac sans lecteur ne quitterait pas.
                shell.evaluate(cx);
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque source d'icônes se lit par `Assets` : celles de
    /// gpui-component, celles de la barre (`ExtraIcons`, absentes du jeu par
    /// défaut, que `gpui_kit_assets::Assets` refuse d'une erreur), et les
    /// dessins de l'app.
    #[test]
    fn every_icon_source_loads() {
        for path in [
            "icons/settings.svg",
            "icons/volume-2.svg",
            "icons/headphones.svg",
            "icons/list.svg",
            "icons/pencil.svg",
            "icons/play-fill.svg",
            "icons/speaker-wave-3.svg",
            "icons/airplay-audio.svg",
        ] {
            let found = Assets.load(path);
            assert!(
                matches!(found, Ok(Some(_))),
                "{path} : {:?}",
                found.map(|f| f.map(|b| b.len()))
            );
        }
        // Un chemin inconnu reste une erreur, comme chez gpui-component.
        assert!(Assets.load("icons/inconnue.svg").is_err());
    }
}
