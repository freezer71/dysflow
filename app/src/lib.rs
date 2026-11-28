//! Lecteur Dysflow en interface graphique (GPUI).

pub mod autostart;
pub mod contents;
pub mod desktop;
pub mod editor;
pub mod fonts;
pub mod frame;
pub mod help;
pub mod inputs;
pub mod instance;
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
pub mod startup;
pub mod theme;
pub mod timeline;
pub mod tray;
pub mod transport;
pub mod window;

use std::borrow::Cow;
use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use dysflow::config::{Config, Theme};
use dysflow::reader::build::app_reader;
use dysflow::reader::handle::ReaderHandle;
use gpui::{App, AppContext, AssetSource, Entity, SharedString, Styled};

use crate::session::Session;
use crate::window::MainWindow;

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
        Crosshair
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

/// Ouvre l'application et sa fenêtre principale ; `path` (l'argument de la
/// ligne de commande) s'ouvre aussitôt, sans bloquer l'interface (voir
/// `MainWindow::new`). La fenêtre ouverte, l'installation de la voix est
/// demandée au cœur (`startup::first_launch`) : la voix de repli lit en
/// attendant. La dernière fenêtre fermée quitte l'app. Sans fenêtre
/// possible (pas de GPU, pas d'écran) : `startup::no_gpu_message` sur la
/// sortie d'erreur (et, sous Windows, sans console, dans une boîte du
/// système), et le code de sortie 1.
pub fn run(path: Option<PathBuf>) {
    // Avant tout, avant le moindre fil : ONNX Runtime lit cette variable à
    // son premier environnement (voir `tts::kokoro::onnx::NO_TELEMETRY`).
    // Édition 2021 : `set_var` n'est pas `unsafe`, mais n'est sûr que sans
    // autre fil qui lirait l'environnement. Ici aucun n'existe encore : ni
    // le fil du lecteur (`ReaderHandle::spawn`, plus bas), ni ceux de GPUI
    // (`application()`), ni ceux d'un téléchargement.
    std::env::set_var("ORT_DISABLE_TELEMETRY", "1");
    // La langue et le thème se lisent avant la fenêtre : elle s'ouvre
    // directement dans les bons, sans changer sous les yeux. Un petit
    // fichier lu une fois, avant que l'interface n'existe ; le lecteur
    // reçoit la même lecture.
    let loaded = Config::load();
    dysflow::i18n::set_ui_lang(settings::ui_lang_for(&loaded.0.app.ui_language));
    let theme = loaded.0.app.theme;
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
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            // La partie visible de l'écran principal (sans la barre des
            // menus ni le Dock) : la fenêtre s'y place comme sur le Mac.
            let display = cx.primary_display().map(|d| d.visible_bounds());
            let options = frame::window_options(display);
            let slot: Rc<RefCell<Option<Entity<MainWindow>>>> = Rc::default();
            let out = Rc::clone(&slot);
            let shared = Arc::clone(&session);
            let opened = cx.open_window(options, move |window, cx| {
                let main = MainWindow::build(shared, path, window, cx);
                *out.borrow_mut() = Some(main.clone());
                cx.new(|cx| {
                    let root = gpui_component::Root::new(main, window, cx);
                    // Sur le Mac, la fenêtre est transparente : seul le
                    // rectangle arrondi du lecteur se peint (`MainWindow`).
                    if cfg!(target_os = "macos") {
                        root.bg(gpui::transparent_black())
                    } else {
                        root
                    }
                })
            });
            // Ici, l'échec de la fenêtre est une erreur rendue : Metal
            // (« accessing a compatible Metal device »), wgpu sous Linux,
            // Windows démarré sans tête (par SSH : « cannot open windows
            // while headless »). L'absence de DirectX, elle, est une panique
            // au démarrage (crochet plus haut). `cx.quit()` ne rendrait pas
            // de code 1 (sous macOS, `terminate:` sort avec 0) : on sort ici.
            if let Err(err) = opened {
                exit_without_window(&format!("{err:#}"));
            }
            // Seulement une fois la fenêtre là : sans elle, télécharger un
            // modèle de voix ne servirait à rien.
            let reply = startup::first_launch(&session);
            if let Some(main) = slot.borrow().clone() {
                main.update(cx, |m, cx| {
                    m.watch_voice_setup(reply, cx);
                    // Les vraies sorties audio : ici seulement, les essais
                    // n'en énumèrent jamais.
                    m.bar().clone().update(cx, |bar, cx| {
                        bar.set_output_source(Arc::new(dysflow::audio::player::output_devices), cx)
                    });
                });
            }
            cx.activate(true);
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
