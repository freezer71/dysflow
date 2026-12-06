//! La page des réglages, le thème et les polices, en headless : un vrai
//! lecteur muet sur son fil (`silent_reader`, `Player::silent()`), la
//! plateforme de test de GPUI. Aucune fenêtre réelle, aucun son, aucun
//! téléchargement. Le seul `config.toml` écrit l'est dans un dossier
//! temporaire du test (feature `test-paths` du cœur, plus un chemin donné).
//!
//! La langue de l'interface est globale (`i18n::set_ui_lang`) : chaque essai
//! de ce fichier prend le même verrou, et celui qui la change la rétablit.

use std::borrow::Cow;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use dysflow::audio::Player;
use dysflow::config::{Config, Theme, READING_FONTS, READING_SIZE_MAX, READING_SIZE_MIN};
use dysflow::i18n::{set_ui_lang, ui_lang, UiLang};
use dysflow::reader::build::silent_reader;
use dysflow::reader::handle::{ReaderHandle, Request};
use dysflow::reader::Reader;
use dysflow::tr;
use dysflow::tts::silent::SilentEngine;
use dysflow::tts::TtsEngine;
use dysflow_app::autostart::{login_support, LoginItem, LoginSupport};
use dysflow_app::desktop::{self, Prefs};
use dysflow_app::dictation::DictationRequests;
use dysflow_app::fonts;
#[cfg(not(windows))]
use dysflow_app::hotkey::hyprland::HyprSyntax;
use dysflow_app::hotkey::portal::FakePortal;
use dysflow_app::hotkey::service::ShortcutService;
use dysflow_app::hotkey::{Action, FakeGrabber, Grabber, Hotkey};
use dysflow_app::session::Session;
use dysflow_app::settings::models::Table;
use dysflow_app::settings::{
    not_yet_available, Section, SettingsMenu, SettingsPage, ShortcutNames, System,
};
use dysflow_app::theme::{self, Appearance};
use dysflow_app::tray::TrayStatus;
use dysflow_app::window::MainWindow;
use gpui::{
    px, size, AppContext as _, Entity, Modifiers, PlatformTextSystem, TestAppContext,
    TestDispatcher, VisualTestContext, WindowAppearance,
};

static SERIAL: Mutex<()> = Mutex::new(());

/// Un essai à la fois : la langue de l'interface est partagée.
fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Rétablit la langue de l'interface à la fin d'un essai, même s'il échoue.
struct LangGuard(UiLang);

impl LangGuard {
    fn keep() -> Self {
        LangGuard(ui_lang())
    }
}

impl Drop for LangGuard {
    fn drop(&mut self) {
        set_ui_lang(self.0);
    }
}

/// Un dossier temporaire propre au test, retiré à la fin.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dysflow-app-settings-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dossier temporaire");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn session() -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(silent_reader)))
}

/// Un lecteur muet qui écrit son `config.toml` à `path` (dossier du test).
fn saving_session(path: PathBuf) -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(move || {
        let mut reader = silent_reader();
        reader.set_persistent(true);
        reader.set_config_path(Some(path));
        reader
    })))
}

/// Un lecteur muet dont le modèle est Kokoro : ses voix sont rangées par
/// langue. Rien ne se charge ni ne sonne (`SilentEngine`, `Player::silent`).
fn kokoro_session() -> Arc<Session> {
    Arc::new(Session::new(ReaderHandle::spawn(|| {
        let mut config = Config::default();
        config.reading.autoplay = false;
        config.app.keep_voice_minutes = -1;
        config.engine.family = "kokoro".into();
        let mut reader = Reader::new(
            config,
            Box::new(|_| Arc::new(SilentEngine) as Arc<dyn TtsEngine>),
            Box::new(|_: &str| Player::silent()),
            Instant::now(),
        );
        reader.set_persistent(false);
        reader
    })))
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn settle(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    draw(cx);
}

/// La fenêtre principale dans une fenêtre de test, sous la racine de
/// gpui-component, comme dans `run`.
fn window<'a>(
    cx: &'a mut TestAppContext,
    session: &Arc<Session>,
) -> (Entity<MainWindow>, &'a mut VisualTestContext) {
    cx.update(gpui_component::init);
    let slot: Rc<RefCell<Option<Entity<MainWindow>>>> = Rc::default();
    let shared = Arc::clone(session);
    let out = Rc::clone(&slot);
    let (_, cx) = cx.add_window_view(move |window, cx| {
        let main = MainWindow::build(shared, None, window, cx);
        *out.borrow_mut() = Some(main.clone());
        gpui_component::Root::new(main, window, cx)
    });
    cx.simulate_resize(size(px(900.0), px(640.0)));
    cx.run_until_parked();
    draw(cx);
    let main = slot.borrow().clone().expect("la fenêtre principale");
    (main, cx)
}

fn command(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("cmd-{key}")
    } else {
        format!("ctrl-{key}")
    }
}

/// ⌘, (Ctrl+, hors du Mac) : la fenêtre des réglages s'ouvre et ses
/// réglages arrivent. Rendue la page, et un contexte de test sur cette
/// fenêtre (ses touches, ses rendus, ses éléments).
fn open_settings(
    main: &Entity<MainWindow>,
    cx: &mut VisualTestContext,
) -> (Entity<SettingsPage>, VisualTestContext) {
    cx.simulate_keystrokes(&command(","));
    settle(cx);
    let handle = main
        .read_with(cx, |m, _| m.settings_window())
        .expect("la fenêtre des réglages s'ouvre");
    let mut sw = VisualTestContext::from_window(handle, cx);
    settle(&mut sw);
    let page = main.read_with(cx, |m, _| m.settings().clone());
    assert!(
        page.read_with(cx, |p, _| p.loaded()),
        "les réglages sont lus"
    );
    (page, sw)
}

/// La fenêtre des réglages est ouverte.
fn settings_open(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
    main.read_with(cx, |m, _| m.settings_window()).is_some()
}

#[gpui::test]
fn every_change_is_saved_at_once(cx: &mut TestAppContext) {
    let _serial = serial();
    let dir = Scratch::new("saved");
    let path = dir.0.join("config.toml");
    let session = saving_session(path.clone());
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);

    page.update(cx, |p, cx| p.set_speed(1.5, cx));
    settle(cx);
    let saved = Config::read_from(&path).expect("config.toml est écrit tout de suite");
    assert_eq!(saved.voice.speed, 1.5);
    page.read_with(cx, |p, _| {
        assert_eq!(p.values().map(|v| v.speed), Some(1.5));
        assert_eq!(p.error(), None);
    });

    // Chaque réglage, sans bouton « Enregistrer ».
    page.update(cx, |p, cx| p.set_reading_font("openDyslexic", cx));
    settle(cx);
    let saved = Config::read_from(&path).unwrap();
    assert_eq!(saved.reading.font, "openDyslexic");
    page.update(cx, |p, cx| p.set_theme(Theme::Dark, cx));
    settle(cx);
    assert_eq!(Config::read_from(&path).unwrap().app.theme, Theme::Dark);
}

#[gpui::test]
fn a_saved_change_applies_to_the_reading_view(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);
    let reading = main.read_with(cx, |m, _| m.reading().clone());
    assert_eq!(reading.read_with(cx, |r, _| r.font_size()), 22.0);

    page.update(cx, |p, cx| p.set_reading_size(30.0, cx));
    settle(cx);
    assert_eq!(
        reading.read_with(cx, |r, _| r.font_size()),
        30.0,
        "la vue de lecture relit ses réglages"
    );
}

/// Le menu « Voix » du Mac : toutes les voix du modèle, une seule liste ;
/// la voix choisie lit le français comme l'anglais (`family_voice`).
#[gpui::test]
fn one_voice_list_for_every_language(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = kokoro_session();
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);
    let all = session
        .ask(|r| r.capabilities().voices)
        .expect("le lecteur répond");
    assert!(all.iter().any(|v| v.language == "fr") && all.iter().any(|v| v.language == "en"));
    assert_eq!(page.read_with(cx, |p, _| p.voice_options()), all);

    page.update(cx, |p, cx| p.choose_voice("am_fenrir", cx));
    settle(cx);
    for language in ["fr", "en"] {
        let chosen = session
            .ask(move |r| r.settings().voices_by_language.get(language).cloned())
            .flatten();
        assert_eq!(chosen.as_deref(), Some("am_fenrir"), "en {language}");
    }
    assert_eq!(page.read_with(cx, |p, _| p.current_voice()), "am_fenrir");
}

#[gpui::test]
fn font_size_is_clamped(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);
    let slider = page.read_with(cx, |p, _| p.size_slider().clone());
    slider.read_with(cx, |s, _| {
        assert_eq!(s.min_value(), READING_SIZE_MIN);
        assert_eq!(s.max_value(), READING_SIZE_MAX);
    });

    page.update(cx, |p, cx| p.set_reading_size(8.0, cx));
    settle(cx);
    assert_eq!(
        page.read_with(cx, |p, _| p.values().unwrap().reading_size),
        14.0
    );
    assert_eq!(session.ask(|r| r.settings().reading_size), Some(14.0));

    page.update(cx, |p, cx| p.set_reading_size(99.0, cx));
    settle(cx);
    assert_eq!(
        page.read_with(cx, |p, _| p.values().unwrap().reading_size),
        40.0
    );
    assert_eq!(session.ask(|r| r.settings().reading_size), Some(40.0));
    assert_eq!(slider.read_with(cx, |s, _| s.value().end()), 40.0);
}

#[gpui::test]
fn ui_language_switches_live(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);
    assert_eq!(page.read_with(cx, |p, _| p.title()), "Réglages");
    let before = main.read_with(cx, |m, _| m.renders());

    page.update(cx, |p, cx| p.set_ui_language("en", cx));
    settle(cx);
    assert_eq!(ui_lang(), UiLang::En, "par i18n::set_ui_lang");
    assert_eq!(page.read_with(cx, |p, _| p.title()), "Settings");
    assert!(
        main.read_with(cx, |m, _| m.renders()) > before,
        "toute la fenêtre se redessine dans la nouvelle langue"
    );
    assert_eq!(
        session.ask(|r| r.settings().ui_language).as_deref(),
        Some("en")
    );

    page.update(cx, |p, cx| p.set_ui_language("fr", cx));
    settle(cx);
    assert_eq!(ui_lang(), UiLang::Fr);
    assert_eq!(page.read_with(cx, |p, _| p.title()), "Réglages");
}

#[gpui::test]
fn theme_system_follows_appearance(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let component_background = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| gpui_component::Theme::global(cx).background)
    };

    // « Système », le système clair : la palette claire, jusque dans les
    // composants de gpui-component.
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    assert_eq!(component_background(cx), theme::LIGHT.background());

    main.update_in(cx, |m, window, cx| {
        m.system_appearance_changed(WindowAppearance::Dark, window, cx)
    });
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Dark);
    assert_eq!(component_background(cx), theme::DARK.background());
    assert!(cx.update(|_, cx| gpui_component::Theme::global(cx).is_dark()));

    // Un thème choisi ne suit plus le système.
    let (page, _sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.set_theme(Theme::Light, cx));
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    assert_eq!(component_background(cx), theme::LIGHT.background());

    // Sous un thème imposé, la fenêtre renvoie ce thème : ignoré.
    main.update_in(cx, |m, window, cx| {
        m.system_appearance_changed(WindowAppearance::Dark, window, cx)
    });
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);

    // Revenir à « Système » relit le système (clair, sur la plateforme de
    // test), puis le suit de nouveau.
    page.update(cx, |p, cx| p.set_theme(Theme::System, cx));
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    main.update_in(cx, |m, window, cx| {
        m.system_appearance_changed(WindowAppearance::Dark, window, cx)
    });
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Dark);
    assert_eq!(component_background(cx), theme::DARK.background());
}

#[gpui::test]
fn increase_contrast_overrides_an_imposed_theme(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let component_background = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| gpui_component::Theme::global(cx).background)
    };

    // « Augmenter le contraste » passe devant un thème imposé.
    let (page, _sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.set_theme(Theme::Light, cx));
    settle(cx);
    cx.update(|_, cx| theme::set_increase_contrast(true, cx));
    settle(cx);
    assert_eq!(
        cx.update(|_, cx| theme::appearance(cx)),
        Appearance::Contrast
    );
    assert_eq!(component_background(cx), theme::CONTRAST.background());
    assert!(cx.update(|_, cx| gpui_component::Theme::global(cx).is_dark()));

    // Le contraste retiré, le thème imposé revient.
    cx.update(|_, cx| theme::set_increase_contrast(false, cx));
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    assert_eq!(component_background(cx), theme::LIGHT.background());
}

/// Les réglages du système (contraste, animations) passent par
/// `desktop::apply` ; sans `Source` (les essais), `refresh` ne lit rien.
#[gpui::test]
fn apply_switches_contrast_and_motion(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (_main, cx) = window(cx, &session);

    cx.update(|_, cx| desktop::refresh(cx));
    settle(cx);
    assert_eq!(cx.update(|_, cx| desktop::current(cx)), Prefs::default());
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    assert!(!cx.update(|_, cx| cx.reduce_motion()));

    cx.update(|_, cx| {
        desktop::apply(
            Prefs {
                increase_contrast: true,
                reduce_motion: true,
            },
            cx,
        )
    });
    settle(cx);
    assert_eq!(
        cx.update(|_, cx| theme::appearance(cx)),
        Appearance::Contrast
    );
    assert!(cx.update(|_, cx| cx.reduce_motion()));

    // Une activation de la fenêtre relit (`refresh`) : sans `Source`, les
    // réglages appliqués restent.
    cx.update(|_, cx| desktop::refresh(cx));
    settle(cx);
    assert_eq!(
        cx.update(|_, cx| theme::appearance(cx)),
        Appearance::Contrast
    );
}

#[gpui::test]
fn preview_never_plays_in_tests(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);

    page.update(cx, |p, cx| p.listen(cx));
    settle(cx);
    // L'aperçu est allé jusqu'au lecteur, qui n'a qu'une sortie muette
    // (`Player::silent()`) : il le refuse, rien ne sonne.
    let line = page.read_with(cx, |p, _| p.preview_line());
    assert_eq!(
        line.as_deref(),
        Some(dysflow::tts::preview::AUDIO_MISSING.get())
    );
    assert!(!session.snapshot().preview.playing);
}

#[gpui::test]
fn installing_a_voice_never_downloads_in_tests(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);
    // Une voix du catalogue que ce lecteur propose, sinon la première de
    // lecture (sans moteur compilé, la liste n'a que la voix du système).
    let id = page
        .read_with(cx, |p, _| p.models())
        .into_iter()
        .find(|m| !m.installed && !m.system)
        .map(|m| m.id)
        .unwrap_or_else(|| {
            dysflow::models::CATALOG
                .iter()
                .find(|m| m.kind == dysflow::models::Kind::Speech)
                .expect("une voix de lecture au catalogue")
                .id
                .to_string()
        });

    page.update(cx, |p, cx| p.install(&id, cx));
    settle(cx);
    // La requête est partie ; le lecteur hors disque la refuse sans rien
    // télécharger, et la page le dit sous le tableau des modèles, comme
    // le Mac (`table_error`, plus l'erreur générale de la page).
    assert!(page.read_with(cx, |p, _| p.table_error().is_some()));
    assert!(session.snapshot().download.is_none());
}

/// ⌘, ouvre une fenêtre à part, la barre latérale au clavier ; Échap la
/// ferme et rend la main à la fenêtre de lecture ; ⌘, la rouvre, et une
/// seconde fois la ramène devant sans en ouvrir une autre.
#[gpui::test]
fn settings_open_and_close_from_the_keyboard(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    assert!(
        cx.debug_bounds("settings").is_some(),
        "le bouton ⚙ de la barre"
    );
    let (page, mut sw) = open_settings(&main, cx);
    assert!(sw.debug_bounds("settings-page").is_some());
    assert!(
        cx.debug_bounds("settings-page").is_none(),
        "rien dans la fenêtre de lecture"
    );
    let sidebar = page.read_with(cx, |p, _| p.sidebar_focus().clone());
    assert!(
        sw.update(|window, _| sidebar.is_focused(window)),
        "la barre latérale a le clavier"
    );
    sw.simulate_keystrokes("escape");
    settle(cx);
    assert!(!settings_open(&main, cx));

    // ⌘, rouvre ; ⌘, encore : la même fenêtre, devant.
    let (_, _sw) = open_settings(&main, cx);
    let first = main.read_with(cx, |m, _| m.settings_window());
    cx.simulate_keystrokes(&command(","));
    settle(cx);
    assert_eq!(main.read_with(cx, |m, _| m.settings_window()), first);
    assert_eq!(cx.windows().len(), 2, "une seule fenêtre de réglages");
}

/// ⌘W ferme la fenêtre des réglages, comme sur le Mac.
#[gpui::test]
fn command_w_closes_the_settings(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (_, mut sw) = open_settings(&main, cx);
    sw.simulate_keystrokes(&command("w"));
    settle(cx);
    assert!(!settings_open(&main, cx));
    assert_eq!(cx.windows().len(), 1);
}

/// ↑ et ↓ dans la barre latérale changent de section, dans l'ordre du Mac,
/// sans boucler.
#[gpui::test]
fn arrows_move_through_the_sidebar(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_settings(&main, cx);
    let sections = Section::available();
    assert_eq!(page.read_with(cx, |p, _| p.section()), sections[0]);
    for expected in sections.iter().skip(1) {
        sw.simulate_keystrokes("down");
        settle(&mut sw);
        assert_eq!(page.read_with(cx, |p, _| p.section()), *expected);
    }
    sw.simulate_keystrokes("down");
    settle(&mut sw);
    assert_eq!(
        page.read_with(cx, |p, _| p.section()),
        *sections.last().unwrap(),
        "la dernière reste"
    );
    sw.simulate_keystrokes("up");
    settle(&mut sw);
    assert_eq!(
        page.read_with(cx, |p, _| p.section()),
        sections[sections.len() - 2]
    );
}

#[gpui::test]
fn opening_the_page_never_waits_for_the_reader(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    // Le fil du lecteur est occupé (une ouverture longue, par exemple).
    session.send(Request::Ask(Box::new(|_| {
        std::thread::sleep(Duration::from_millis(600))
    })));
    let started = Instant::now();
    main.update_in(cx, |m, window, cx| m.open_settings(window, cx));
    assert!(started.elapsed() < Duration::from_millis(200));
    let page = main.read_with(cx, |m, _| m.settings().clone());
    assert!(
        !page.read_with(cx, |p, _| p.loaded()),
        "en attendant, rien n'est lu"
    );
    settle(cx);
    assert!(page.read_with(cx, |p, _| p.loaded()));
}

/// Un système de texte sans aucune police : seules celles que l'app
/// enregistre y sont. Les familles se lisent dans la table `name` des
/// fichiers reçus ; le reste est celui de la plateforme de test.
#[derive(Default)]
struct BareTextSystem {
    families: Mutex<Vec<String>>,
}

impl PlatformTextSystem for BareTextSystem {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> gpui::Result<()> {
        let mut families = self.families.lock().unwrap();
        for font in fonts {
            families.push(family_name(&font).expect("une table name lisible"));
        }
        Ok(())
    }

    fn all_font_names(&self) -> Vec<String> {
        self.families.lock().unwrap().clone()
    }

    fn font_id(&self, descriptor: &gpui::Font) -> gpui::Result<gpui::FontId> {
        gpui::NoopTextSystem.font_id(descriptor)
    }

    fn font_metrics(&self, font_id: gpui::FontId) -> gpui::FontMetrics {
        gpui::NoopTextSystem.font_metrics(font_id)
    }

    fn typographic_bounds(
        &self,
        font_id: gpui::FontId,
        glyph_id: gpui::GlyphId,
    ) -> gpui::Result<gpui::Bounds<f32>> {
        gpui::NoopTextSystem.typographic_bounds(font_id, glyph_id)
    }

    fn advance(
        &self,
        font_id: gpui::FontId,
        glyph_id: gpui::GlyphId,
    ) -> gpui::Result<gpui::Size<f32>> {
        gpui::NoopTextSystem.advance(font_id, glyph_id)
    }

    fn glyph_for_char(&self, font_id: gpui::FontId, ch: char) -> Option<gpui::GlyphId> {
        gpui::NoopTextSystem.glyph_for_char(font_id, ch)
    }

    fn glyph_raster_bounds(
        &self,
        params: &gpui::RenderGlyphParams,
    ) -> gpui::Result<gpui::Bounds<gpui::DevicePixels>> {
        gpui::NoopTextSystem.glyph_raster_bounds(params)
    }

    fn rasterize_glyph(
        &self,
        params: &gpui::RenderGlyphParams,
        raster_bounds: gpui::Bounds<gpui::DevicePixels>,
    ) -> gpui::Result<(gpui::Size<gpui::DevicePixels>, Vec<u8>)> {
        gpui::NoopTextSystem.rasterize_glyph(params, raster_bounds)
    }

    fn layout_line(
        &self,
        text: &str,
        font_size: gpui::Pixels,
        runs: &[gpui::FontRun],
    ) -> gpui::LineLayout {
        gpui::NoopTextSystem.layout_line(text, font_size, runs)
    }

    fn recommended_rendering_mode(
        &self,
        font_id: gpui::FontId,
        font_size: gpui::Pixels,
    ) -> gpui::TextRenderingMode {
        gpui::NoopTextSystem.recommended_rendering_mode(font_id, font_size)
    }
}

/// La famille d'une police TrueType ou OpenType : l'identifiant 16
/// (famille typographique) s'il y est, sinon le 1.
fn family_name(font: &[u8]) -> Option<String> {
    let u16_at = |at: usize| Some(u16::from_be_bytes(font.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_be_bytes(font.get(at..at + 4)?.try_into().ok()?));
    let tables = u16_at(4)? as usize;
    let name = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|&at| font.get(at..at + 4) == Some(b"name"))
        .and_then(|at| u32_at(at + 8))? as usize;
    let count = u16_at(name + 2)? as usize;
    let strings = name + u16_at(name + 4)? as usize;
    let mut found: Vec<(u16, String)> = Vec::new();
    for i in 0..count {
        let record = name + 6 + 12 * i;
        let (platform, id) = (u16_at(record)?, u16_at(record + 6)?);
        let (length, offset) = (u16_at(record + 8)? as usize, u16_at(record + 10)? as usize);
        let bytes = font.get(strings + offset..strings + offset + length)?;
        let text = match platform {
            // Windows : UTF-16 gros-boutiste.
            3 | 0 => String::from_utf16(
                &bytes
                    .chunks(2)
                    .map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))
                    .collect::<Vec<_>>(),
            )
            .ok()?,
            1 => bytes.iter().map(|&b| b as char).collect(),
            _ => continue,
        };
        if id == 1 || id == 16 {
            found.push((id, text));
        }
    }
    found.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
    found.into_iter().next().map(|(_, text)| text)
}

#[test]
fn fonts_are_embedded() {
    let _serial = serial();
    let text_system = Arc::new(BareTextSystem::default());
    let cx = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        None,
        Arc::clone(&text_system) as Arc<dyn PlatformTextSystem>,
    );
    assert!(
        cx.update(|cx| cx.text_system().all_font_names()).is_empty(),
        "aucune police du système"
    );
    cx.update(|cx| dysflow_app::init(cx, Theme::System));
    let names = cx.update(|cx| cx.text_system().all_font_names());
    for id in READING_FONTS {
        let family = fonts::family(id);
        assert!(
            names.iter().any(|n| n == family),
            "{family} est embarquée : {names:?}"
        );
    }
    for family in ["Literata", "Atkinson Hyperlegible", "OpenDyslexic"] {
        assert!(names.iter().any(|n| n == family), "{family} : {names:?}");
    }
    // Les quatre styles d'Atkinson et d'OpenDyslexic ; Literata variable
    // (romain, italique) et ses deux gras, que GPUI ne tire pas de l'axe de
    // graisse : rien ne manque pour le gras ni l'italique.
    assert_eq!(fonts::EMBEDDED.len(), 12);
    cx.quit();
}

/// Deux changements de suite, Sombre puis Clair : leurs réponses reviennent
/// par deux tâches d'arrière-plan, sans ordre garanti. Si celle de Clair
/// arrive d'abord, celle de Sombre ne doit rien réappliquer à la fenêtre.
#[gpui::test]
fn an_older_answer_never_overrides_a_newer_setting(cx: &mut TestAppContext) {
    let _serial = serial();
    let scratch = Scratch::new("out-of-order");
    let path = scratch.0.join("config.toml");
    let session = saving_session(path.clone());
    let (main, cx) = window(cx, &session);
    let (page, _sw) = open_settings(&main, cx);
    // Le lecteur est occupé : les vraies réponses attendent.
    session.send(Request::Ask(Box::new(|_| {
        std::thread::sleep(Duration::from_millis(300))
    })));
    page.update(cx, |p, cx| p.set_theme(Theme::Dark, cx));
    let dark = page.read_with(cx, |p, _| p.last_sent());
    page.update(cx, |p, cx| p.set_theme(Theme::Light, cx));
    let light = page.read_with(cx, |p, _| p.last_sent());
    let base = page.read_with(cx, |p, _| p.values().cloned().unwrap());
    let mut light_view = base.clone();
    light_view.theme = Theme::Light;
    let mut dark_view = base;
    dark_view.theme = Theme::Dark;

    // Dans le désordre : la plus récente d'abord.
    page.update(cx, |p, cx| p.deliver_saved(light, light_view, cx));
    page.update(cx, |p, cx| p.deliver_saved(dark, dark_view, cx));
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    assert_eq!(
        page.read_with(cx, |p, _| p.values().unwrap().theme),
        Theme::Light
    );

    // Puis les vraies réponses, dans l'ordre du lecteur : rien ne bouge.
    settle(cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    assert_eq!(Config::read_from(&path).unwrap().app.theme, Theme::Light);
}

/// Le fil du lecteur occupé plus de 5 s (une ouverture longue, l'OCR, le
/// chargement d'une voix) : le réglage attend, « Enregistrement… », puis
/// s'applique à la fenêtre quand la réponse arrive.
#[gpui::test]
fn a_slow_reader_still_applies_the_setting_to_the_window(cx: &mut TestAppContext) {
    let _serial = serial();
    let scratch = Scratch::new("slow-reader");
    let path = scratch.0.join("config.toml");
    let session = saving_session(path.clone());
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_settings(&main, cx);
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Light);
    session.send(Request::Ask(Box::new(|_| {
        std::thread::sleep(Duration::from_millis(5_500))
    })));
    page.update(cx, |p, cx| p.set_theme(Theme::Dark, cx));
    assert!(page.read_with(cx, |p, _| p.saving()), "« Enregistrement… »");
    draw(&mut sw);
    assert!(
        sw.debug_bounds("settings-saving").is_some(),
        "l'attente se voit"
    );

    settle(cx);
    page.read_with(cx, |p, _| {
        assert!(!p.saving());
        assert_eq!(p.error(), None);
    });
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Dark);
    assert_eq!(Config::read_from(&path).unwrap().app.theme, Theme::Dark);
}

/// Un clic au milieu d'un élément, puis un rendu.
fn click_on(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} est affiché"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    settle(cx);
}

/// Une fenêtre des réglages assez haute pour que toute la section tienne
/// sans défiler.
fn tall(sw: &mut VisualTestContext) {
    sw.simulate_resize(size(px(880.0), px(1600.0)));
    settle(sw);
}

/// La fenêtre des réglages ouverte sur Affichage : la police, le thème et
/// la langue de l'interface.
fn open_display(
    main: &Entity<MainWindow>,
    cx: &mut VisualTestContext,
) -> (Entity<SettingsPage>, VisualTestContext) {
    let (page, mut sw) = open_settings(main, cx);
    page.update(cx, |p, cx| p.select(Section::Affichage, cx));
    tall(&mut sw);
    (page, sw)
}

#[gpui::test]
fn menus_change_the_settings(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_display(&main, cx);

    click_on(&mut sw, "settings-theme");
    click_on(&mut sw, "settings-theme-2");
    assert_eq!(cx.update(|_, cx| theme::appearance(cx)), Appearance::Dark);
    assert!(
        sw.debug_bounds("settings-theme-2").is_none(),
        "le menu se referme"
    );

    click_on(&mut sw, "settings-font");
    click_on(&mut sw, "settings-font-openDyslexic");
    assert_eq!(
        page.read_with(cx, |p, _| p.values().unwrap().reading_font.clone()),
        "openDyslexic"
    );

    click_on(&mut sw, "settings-ui-language");
    click_on(&mut sw, "settings-ui-language-2");
    assert_eq!(
        session.ask(|r| r.settings().ui_language).as_deref(),
        Some("en")
    );
}

/// Les lignes du Mac : le contrôle contre le bord droit de la carte (volet
/// à 36 de la fenêtre, carte à 20), le curseur de `SLIDER_WIDTH` à droite.
#[gpui::test]
fn rows_put_the_control_on_the_right(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (_page, mut sw) = open_display(&main, cx);
    let page = sw.debug_bounds("settings-page").expect("la page");
    let pane_left = page.left() + px(dysflow_app::settings::SIDEBAR_WIDTH);
    let middle = pane_left + (page.right() - pane_left) / 2.0;
    let inner_right = page.right() - px(56.0);

    let theme = sw.debug_bounds("settings-theme").expect("le menu du thème");
    assert!(theme.left() > middle, "{theme:?} dans {page:?}");
    assert!((theme.right() - inner_right).abs() < px(1.0), "{theme:?}");

    let slider = sw.debug_bounds("settings-size").expect("le curseur");
    assert_eq!(slider.size.width, px(dysflow_app::settings::SLIDER_WIDTH));
    assert!(slider.left() > middle, "{slider:?} dans {page:?}");
    assert!(
        slider.right() <= inner_right - px(40.0),
        "la valeur tient à droite : {slider:?}"
    );
}

/// Chaque menu de la section s'ouvre, se parcourt et se choisit au
/// clavier : Tab jusqu'à lui, Entrée, ↓, Entrée. Échap referme un menu
/// ouvert sans fermer la fenêtre.
#[gpui::test]
fn menus_work_from_the_keyboard(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_display(&main, cx);
    let sw = &mut sw;

    let tab_to = |sw: &mut VisualTestContext, menu: SettingsMenu| {
        let focus = page.read_with(sw, |p, _| p.menu_focus(menu).clone());
        for _ in 0..40 {
            if sw.update(|window, _| focus.is_focused(window)) {
                return;
            }
            sw.simulate_keystrokes("tab");
            draw(sw);
        }
        panic!("Tab n'atteint pas le menu {menu:?}");
    };
    let open = |sw: &mut VisualTestContext, first: &'static str| {
        sw.simulate_keystrokes("enter");
        settle(sw);
        assert!(
            sw.debug_bounds(first).is_some(),
            "Entrée ouvre le menu ({first})"
        );
    };

    // Le thème : Système, Clair, Sombre ; ↓ part du premier.
    tab_to(sw, SettingsMenu::Theme);
    open(sw, "settings-theme-0");
    sw.simulate_keystrokes("down down down enter");
    settle(sw);
    assert_eq!(sw.update(|_, cx| theme::appearance(cx)), Appearance::Dark);
    assert!(
        sw.debug_bounds("settings-theme-0").is_none(),
        "le menu se referme"
    );

    // Échap dans un menu ouvert le referme, la fenêtre reste.
    open(sw, "settings-theme-0");
    sw.simulate_keystrokes("escape");
    settle(sw);
    assert!(sw.debug_bounds("settings-theme-0").is_none());
    assert!(settings_open(&main, cx));

    // La police : Literata, Atkinson Hyperlegible, OpenDyslexic.
    tab_to(sw, SettingsMenu::Font);
    open(sw, "settings-font-literata");
    sw.simulate_keystrokes("down down enter");
    settle(sw);
    assert_eq!(
        page.read_with(sw, |p, _| p.values().unwrap().reading_font.clone()),
        "atkinson"
    );

    // La langue de l'interface : Système, Français, English.
    tab_to(sw, SettingsMenu::UiLanguage);
    open(sw, "settings-ui-language-0");
    sw.simulate_keystrokes("down down down enter");
    settle(sw);
    assert_eq!(ui_lang(), UiLang::En);
}

/// Sous Linux et Windows (`System::Other`, montré ici sur le Mac des
/// essais) : la section Dictée existe, sans « Dictée de macOS », avec les
/// modèles que le moteur de ces systèmes calculera (Parakeet v3 · int8),
/// aucun utilisé. Un clic dessus ne télécharge rien : la ligne est grisée.
#[gpui::test]
fn dictation_elsewhere_lists_parakeet_int8_and_downloads_nothing(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    assert!(Section::available().contains(&Section::Dictee));
    // Avant l'ouverture, qui lit le catalogue.
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, _| p.set_system(System::Other));
    let (page, mut sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.select(Section::Dictee, cx));
    tall(&mut sw);
    assert_eq!(page.read_with(cx, |p, _| p.section()), Section::Dictee);

    let rows = page.read_with(cx, |p, _| p.table_rows(Table::Dictation));
    let ids: Vec<_> = rows.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        ["parakeet_tdt_v3_int8", "whisper_small_int8", "whisper_large_v3_turbo_int8"],
        "pas de dictée du système"
    );
    let int8 = &rows[0];
    assert_eq!(int8.name, "Parakeet v3 · int8");
    assert!(int8.bytes > 0 && !int8.languages_label.is_empty());
    assert!(!int8.active && !int8.system, "aucune ligne utilisée");
    assert!(sw.debug_bounds("settings-model-system-dictation").is_none());

    click_on(&mut sw, "settings-model-parakeet_tdt_v3_int8");
    assert!(
        session.snapshot().download.is_none(),
        "rien ne se télécharge"
    );
    // Sans le moteur (`dictation`), la ligne est grisée : aucune demande
    // ne part au lecteur. Avec lui, le clic en envoie une, comme pour une
    // voix ; le lecteur factice des essais ne connaît pas ce paquet.
    assert_eq!(
        page.read_with(cx, |p, _| p.table_error().is_none()),
        !cfg!(feature = "dictation"),
        "une demande part au lecteur seulement si le moteur est lié"
    );

    // La lecture garde le catalogue du lecteur.
    let speech = page.read_with(cx, |p, _| p.table_rows(Table::Speech));
    assert!(speech.iter().any(|m| m.system), "la voix du système reste");

    // « Dicter » est aussi dans les raccourcis (grisé).
    page.update(cx, |p, cx| p.select(Section::Raccourcis, cx));
    settle(&mut sw);
    assert!(sw.debug_bounds("settings-shortcut-dictation").is_some());
}

/// Sous Linux et Windows, avec le moteur : « Utiliser » sur une dictée
/// installée l'écrit dans la config et la donne au moteur ; elle seule est
/// alors utilisée. Sans le moteur, la table est figée : rien ne change.
#[gpui::test]
fn choosing_an_installed_dictation_model_saves_it_and_tells_the_engine(cx: &mut TestAppContext) {
    use dysflow::reader::settings::voice_model;
    use dysflow_app::dictation::engine::{DictationEngine, FakeEngine, ModelState, MODEL_ID};
    use dysflow_app::settings::Catalog;
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let engine = Arc::new(FakeEngine::new(ModelState::Installed));
    let page = main.read_with(cx, |m, _| m.settings().clone());
    let given: Arc<dyn DictationEngine> = engine.clone();
    page.update(cx, |p, _| {
        p.set_system(System::Other);
        p.set_dictation_engine(given);
        // Parakeet et Whisper small installés, sans disque.
        p.set_catalog_source(|| Catalog {
            models: dysflow::models::dictation_for(&[dysflow::compute::Accelerator::OrtCpu])
                .into_iter()
                .map(|p| {
                    let mut m = voice_model(p, "", true);
                    m.installed = p.id != "whisper_large_v3_turbo_int8";
                    m
                })
                .collect(),
            used: 0,
            free: None,
        });
    });
    let (page, mut sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.select(Section::Dictee, cx));
    tall(&mut sw);
    let used = |page: &Entity<SettingsPage>, sw: &mut VisualTestContext| -> Vec<String> {
        page.read_with(sw, |p, _| p.table_rows(Table::Dictation))
            .into_iter()
            .filter(|m| m.active)
            .map(|m| m.id)
            .collect()
    };
    let engine_on = cfg!(feature = "dictation");
    let parakeet_only: &[&str] = if engine_on { &[MODEL_ID] } else { &[] };
    assert_eq!(used(&page, &mut sw), parakeet_only, "vide : Parakeet");

    click_on(&mut sw, "settings-model-whisper_small_int8");
    let saved = session.settings().unwrap().dictation_model;
    if engine_on {
        assert_eq!(saved, "whisper_small_int8", "écrit dans la config");
        assert_eq!(engine.model_id(), "whisper_small_int8", "donné au moteur");
        assert_eq!(used(&page, &mut sw), ["whisper_small_int8"]);
        // Non installé : le clic télécharge, il ne choisit pas.
        click_on(&mut sw, "settings-model-whisper_large_v3_turbo_int8");
        assert_eq!(engine.model_id(), "whisper_small_int8");
    } else {
        assert_eq!(saved, "", "figée : rien n'est écrit");
        assert_eq!(engine.model_id(), MODEL_ID);
        assert!(used(&page, &mut sw).is_empty());
    }
}

/// Supprimer le modèle de dictée choisi remet le choix à vide, par le même
/// chemin que « Utiliser » : Parakeet est utilisé, le moteur le sait, et le
/// raccourci suivant ne propose pas de retélécharger Whisper (le contrôleur
/// ne télécharge que `model_id`). Supprimer un autre modèle ne change rien.
#[gpui::test]
fn removing_the_chosen_dictation_model_falls_back_to_parakeet(cx: &mut TestAppContext) {
    use dysflow::reader::settings::voice_model;
    use dysflow_app::dictation::engine::{DictationEngine, FakeEngine, ModelState, MODEL_ID};
    use dysflow_app::settings::Catalog;
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let engine = Arc::new(FakeEngine::new(ModelState::Installed));
    let page = main.read_with(cx, |m, _| m.settings().clone());
    let given: Arc<dyn DictationEngine> = engine.clone();
    page.update(cx, |p, _| {
        p.set_system(System::Other);
        p.set_dictation_engine(given);
        p.set_catalog_source(|| Catalog {
            models: dysflow::models::dictation_for(&[dysflow::compute::Accelerator::OrtCpu])
                .into_iter()
                .map(|p| {
                    let mut m = voice_model(p, "", true);
                    m.installed = true;
                    m
                })
                .collect(),
            used: 0,
            free: None,
        });
    });
    let (page, mut sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.select(Section::Dictee, cx));
    tall(&mut sw);
    page.update(&mut sw, |p, cx| p.use_dictation("whisper_small_int8", cx));
    settle(&mut sw);
    assert_eq!(
        session.settings().unwrap().dictation_model,
        "whisper_small_int8"
    );
    assert_eq!(engine.model_id(), "whisper_small_int8");
    let row = |id: &str, page: &Entity<SettingsPage>, sw: &mut VisualTestContext| {
        page.read_with(sw, |p, _| p.table_rows(Table::Dictation))
            .into_iter()
            .find(|m| m.id == id)
            .unwrap()
    };

    // Un autre modèle supprimé : le choix reste.
    let turbo = row("whisper_large_v3_turbo_int8", &page, &mut sw);
    page.update(&mut sw, |p, cx| {
        p.ask_removal(turbo, cx);
        p.confirm_removal(true, cx);
    });
    settle(&mut sw);
    assert_eq!(
        session.settings().unwrap().dictation_model,
        "whisper_small_int8"
    );
    assert_eq!(engine.model_id(), "whisper_small_int8");

    // Le modèle choisi supprimé : retour à Parakeet.
    let small = row("whisper_small_int8", &page, &mut sw);
    page.update(&mut sw, |p, cx| {
        p.ask_removal(small, cx);
        p.confirm_removal(true, cx);
    });
    settle(&mut sw);
    assert_eq!(
        session.settings().unwrap().dictation_model,
        "",
        "le choix est vidé"
    );
    assert_eq!(page.read_with(&sw, |p, _| p.chosen_dictation()), MODEL_ID);
    assert_eq!(engine.model_id(), MODEL_ID, "le moteur dicte avec Parakeet");
    assert!(
        session.snapshot().download.is_none(),
        "aucun téléchargement de Whisper"
    );
}

/// Sur le Mac, la dictée garde sa ligne « Dictée de macOS », utilisée.
#[gpui::test]
fn dictation_on_the_mac_keeps_macos_dictation(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, _| p.set_system(System::Mac));
    let (page, _sw) = open_settings(&main, cx);
    let rows = page.read_with(cx, |p, _| p.table_rows(Table::Dictation));
    assert_eq!(rows[0].id, "system-dictation");
    assert!(rows[0].active);
    // Le lecteur d'un binaire qui charge Parakeet (`dictation`, Linux et
    // Windows) le liste aussi : sur le vrai Mac, la feature n'est jamais là.
    assert!(cfg!(feature = "dictation") || rows.iter().all(|m| m.id != "parakeet_tdt_v3_int8"));
}

/// L'ouverture à la connexion, sans le vrai système : l'état est une
/// variable, chaque demande est notée ; `fail` fait échouer chaque `set`.
struct FakeLogin {
    on: Mutex<bool>,
    fail: Option<&'static str>,
    /// Chaque lecture échoue avec ce message.
    read_fail: Option<&'static str>,
    calls: Mutex<Vec<bool>>,
    reads: Mutex<usize>,
}

impl FakeLogin {
    fn new(on: bool, fail: Option<&'static str>) -> Self {
        FakeLogin {
            on: Mutex::new(on),
            fail,
            read_fail: None,
            calls: Mutex::new(Vec::new()),
            reads: Mutex::new(0),
        }
    }

    /// Un faux dont l'état ne se lit pas.
    fn unreadable(why: &'static str) -> Self {
        FakeLogin {
            read_fail: Some(why),
            ..FakeLogin::new(false, None)
        }
    }

    fn calls(&self) -> Vec<bool> {
        self.calls.lock().unwrap().clone()
    }

    fn reads(&self) -> usize {
        *self.reads.lock().unwrap()
    }
}

impl LoginItem for FakeLogin {
    fn is_on(&self) -> Result<bool, String> {
        *self.reads.lock().unwrap() += 1;
        match self.read_fail {
            Some(why) => Err(why.to_owned()),
            None => Ok(*self.on.lock().unwrap()),
        }
    }

    fn set(&self, on: bool) -> Result<(), String> {
        self.calls.lock().unwrap().push(on);
        match self.fail {
            Some(why) => Err(why.to_owned()),
            None => {
                *self.on.lock().unwrap() = on;
                Ok(())
            }
        }
    }
}

/// La section Démarrage d'une page qui parle de Linux ou de Windows, avec
/// `support` donné avant l'ouverture.
fn open_startup(
    main: &Entity<MainWindow>,
    support: Option<LoginSupport>,
    cx: &mut VisualTestContext,
) -> (Entity<SettingsPage>, VisualTestContext) {
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, cx| {
        p.set_system(System::Other);
        if let Some(support) = support {
            p.set_login_support(support, cx);
        }
    });
    let (page, mut sw) = open_settings(main, cx);
    page.update(cx, |p, cx| p.select(Section::Demarrage, cx));
    settle(&mut sw);
    (page, sw)
}

#[gpui::test]
fn login_switch_reads_and_changes_the_system_state(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::new(true, None));
    let (page, mut sw) = open_startup(&main, Some(LoginSupport::Ready(fake.clone())), cx);
    assert_eq!(
        page.read_with(cx, |p, _| p.login_state()),
        Some(true),
        "l'état réel"
    );
    assert!(matches!(
        page.read_with(cx, |p, _| p.login_support().clone()),
        LoginSupport::Ready(_)
    ));
    assert!(sw.debug_bounds("settings-login").is_some());
    assert!(sw.debug_bounds("settings-login-why").is_none(), "pas grisé");
    assert!(sw.debug_bounds("settings-login-error").is_none());
    let row = page.read_with(cx, |p, _| p.login_row());
    assert!(row.enabled && row.why.is_none());
    assert!(sw.debug_bounds("settings-login-detail").is_some());

    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(fake.calls(), [false]);
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(false));
    assert!(!*fake.on.lock().unwrap());

    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(fake.calls(), [false, true], "le clic suit l'état relu");
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(true));
    assert!(sw.debug_bounds("settings-login-error").is_none());
}

#[gpui::test]
fn a_login_failure_is_said_and_the_switch_keeps_the_real_state(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::new(false, Some("disque plein")));
    let (page, mut sw) = open_startup(&main, Some(LoginSupport::Ready(fake.clone())), cx);
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(false));

    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(fake.calls(), [true], "la demande est partie");
    assert_eq!(
        page.read_with(cx, |p, _| p.login_state()),
        Some(false),
        "l'interrupteur montre l'état relu, pas celui demandé"
    );
    assert_eq!(
        page.read_with(cx, |p, _| p.login_error().map(str::to_owned)),
        Some("Impossible de changer l'ouverture à la connexion : disque plein".to_owned())
    );
    assert!(
        sw.debug_bounds("settings-login-error").is_some(),
        "l'erreur se voit"
    );
}

#[gpui::test]
fn login_without_an_icon_is_greyed_with_its_reason(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::new(true, None));
    let item: Arc<dyn LoginItem> = fake.clone();
    // Le chemin d'`AppShell` : un mécanisme, mais l'icône est partie.
    let support = login_support(Some(&item), TrayStatus::Gone);
    let (page, mut sw) = open_startup(&main, Some(support), cx);
    assert!(matches!(
        page.read_with(cx, |p, _| p.login_support().clone()),
        LoginSupport::NoTray
    ));
    assert!(
        sw.debug_bounds("settings-login-why").is_some(),
        "grisé, avec sa raison"
    );
    let row = page.read_with(cx, |p, _| p.login_row());
    assert!(!row.enabled);
    assert_eq!(
        row.why,
        Some("Votre bureau n'affiche pas d'icônes de notification : Dysflow ne peut pas rester en fond")
    );
    assert_eq!(
        row.detail, None,
        "pas de « prêt à lire » sous la raison contraire"
    );
    assert!(sw.debug_bounds("settings-login-detail").is_none());
    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(fake.reads(), 0, "jamais lu");
    assert!(fake.calls().is_empty(), "jamais changé");
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), None);
    assert!(sw.debug_bounds("settings-login-error").is_none());
}

#[gpui::test]
fn an_unreadable_login_state_is_said_and_the_switch_waits(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::unreadable("accès refusé"));
    let (page, mut sw) = open_startup(&main, Some(LoginSupport::Ready(fake.clone())), cx);
    assert!(fake.reads() >= 1, "l'état a été demandé");
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), None);
    assert_eq!(
        page.read_with(cx, |p, _| p.login_error().map(str::to_owned)),
        Some("Impossible de lire l'ouverture à la connexion : accès refusé".to_owned())
    );
    assert!(sw.debug_bounds("settings-login-error").is_some());
    let row = page.read_with(cx, |p, _| p.login_row());
    assert!(!row.enabled, "désactivé tant que l'état est inconnu");
    assert_eq!(row.why, None, "sans description");
    assert!(sw.debug_bounds("settings-login-why").is_none());
    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert!(fake.calls().is_empty(), "un état inconnu ne se change pas");
}

/// La page ne relit l'état qu'en passant à `Ready`, pas de `Ready` à
/// `Ready` (chaque `tray_status` d'`AppShell`).
#[gpui::test]
fn login_is_read_again_only_when_it_becomes_ready(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::new(true, None));
    let (page, mut sw) = open_startup(&main, Some(LoginSupport::Ready(fake.clone())), cx);
    let reads = fake.reads();
    assert!(reads >= 1);
    page.update(cx, |p, cx| {
        p.set_login_support(LoginSupport::Ready(fake.clone()), cx)
    });
    settle(&mut sw);
    assert_eq!(fake.reads(), reads, "Ready → Ready : pas de lecture");
    page.update(cx, |p, cx| p.set_login_support(LoginSupport::Pending, cx));
    page.update(cx, |p, cx| {
        p.set_login_support(LoginSupport::Ready(fake.clone()), cx)
    });
    settle(&mut sw);
    assert_eq!(fake.reads(), reads + 1, "Pending → Ready : relu");
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(true));
}

/// Pendant que l'icône démarre (`Pending`) : grisé, sans raison affichée
/// (Ruling 23) ; un clic ne demande rien. L'icône affichée, il s'active.
#[gpui::test]
fn login_while_the_icon_starts_is_greyed_without_reason(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let fake = Arc::new(FakeLogin::new(false, None));
    let (page, mut sw) = open_startup(&main, Some(LoginSupport::Pending), cx);
    assert!(
        sw.debug_bounds("settings-login").is_some(),
        "l'interrupteur est là"
    );
    assert!(
        sw.debug_bounds("settings-login-why").is_none(),
        "aucune raison"
    );
    let row = page.read_with(cx, |p, _| p.login_row());
    assert!(!row.enabled, "grisé");
    assert_eq!(row.why, None, "aucune annonce");
    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert!(fake.calls().is_empty(), "aucun appel");
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), None);

    page.update(cx, |p, cx| {
        p.set_login_support(LoginSupport::Ready(fake.clone()), cx)
    });
    settle(&mut sw);
    assert_eq!(
        page.read_with(cx, |p, _| p.login_state()),
        Some(false),
        "relu"
    );
    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(fake.calls(), [true]);
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), Some(true));
}

#[gpui::test]
fn login_on_the_mac_stays_unavailable(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, _| p.set_system(System::Mac));
    let (page, mut sw) = open_settings(&main, cx);
    page.update(cx, |p, cx| p.select(Section::Demarrage, cx));
    settle(&mut sw);
    assert!(matches!(
        page.read_with(cx, |p, _| p.login_support().clone()),
        LoginSupport::Unavailable
    ));
    assert!(
        sw.debug_bounds("settings-login-why").is_some(),
        "grisé, comme avant"
    );
    let row = page.read_with(cx, |p, _| p.login_row());
    assert!(!row.enabled);
    assert_eq!(row.why, Some(not_yet_available()), "l'annonce d'avant");
    assert_eq!(
        row.detail,
        Some(tr!(
            "In the menu bar, ready to read",
            "Dans la barre des menus, prêt à lire"
        )),
        "le détail du Mac"
    );
    assert!(
        sw.debug_bounds("settings-login-detail").is_some(),
        "le détail est affiché"
    );
    click_on(&mut sw, "settings-login");
    settle(&mut sw);
    assert_eq!(page.read_with(cx, |p, _| p.login_state()), None);
    assert!(sw.debug_bounds("settings-login-error").is_none());
}

// La section Dictée de Linux et de Windows.

/// Les micros d'une doublure : `devices()` seul se lit, jamais le vrai
/// système ni un flux.
struct FakeMics(Vec<String>);

impl dysflow_app::dictation::mic::Microphone for FakeMics {
    fn open(
        &self,
        _device: &str,
        _sink: dysflow_app::dictation::mic::MicSink,
        _on_error: dysflow_app::dictation::mic::MicErrorSink,
    ) -> Result<Box<dyn dysflow_app::dictation::mic::Capture>, dysflow_app::dictation::mic::MicError>
    {
        Err(dysflow_app::dictation::mic::MicError::NoDevice)
    }

    fn devices(&self) -> Vec<String> {
        self.0.clone()
    }
}

/// La section Dictée de `System::Other`, ses micros donnés par `mics`.
fn open_dictation(
    main: &Entity<MainWindow>,
    mics: &[&str],
    cx: &mut VisualTestContext,
) -> (Entity<SettingsPage>, VisualTestContext) {
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, _| {
        p.set_system(System::Other);
        p.set_microphone_source(Arc::new(FakeMics(
            mics.iter().map(|m| m.to_string()).collect(),
        )));
    });
    let (page, mut sw) = open_settings(main, cx);
    page.update(cx, |p, cx| p.select(Section::Dictee, cx));
    tall(&mut sw);
    (page, sw)
}

#[cfg(feature = "dictation")]
#[gpui::test]
fn the_language_row_says_detected_automatically(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_dictation(&main, &[], cx);
    assert!(page.read_with(cx, |p, _| p.dictation_live()));
    set_ui_lang(UiLang::En);
    assert_eq!(
        SettingsPage::dictation_language_value(),
        "Detected automatically"
    );
    set_ui_lang(UiLang::Fr);
    assert_eq!(
        SettingsPage::dictation_language_value(),
        "Détectée automatiquement"
    );
    settle(&mut sw);
    assert!(sw.debug_bounds("settings-dictation-language").is_some());
    // Une information : rien à ouvrir, aucun choix.
    click_on(&mut sw, "settings-dictation-language");
    assert!(sw.debug_bounds("settings-dictation-language-0").is_none());
}

#[cfg(feature = "dictation")]
#[gpui::test]
fn choosing_a_microphone_writes_it(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_dictation(&main, &["Micro USB", "Casque"], cx);
    settle(&mut sw);
    assert_eq!(
        page.read_with(cx, |p, _| p.microphones().to_vec()),
        ["Micro USB", "Casque"],
        "les micros sont lus à l'ouverture de la section"
    );
    assert_eq!(
        page.read_with(cx, |p, _| p.values().unwrap().input_device.clone()),
        ""
    );

    click_on(&mut sw, "settings-microphone");
    assert!(
        sw.debug_bounds("settings-microphone-0").is_some(),
        "Micro du système en tête"
    );
    click_on(&mut sw, "settings-microphone-2");
    settle(&mut sw);
    assert_eq!(
        page.read_with(cx, |p, _| p.values().unwrap().input_device.clone()),
        "Casque"
    );
    assert_eq!(
        session.ask(|r| r.settings().input_device).as_deref(),
        Some("Casque")
    );

    // Le micro du système revient par le premier choix.
    click_on(&mut sw, "settings-microphone");
    click_on(&mut sw, "settings-microphone-0");
    assert_eq!(
        session.ask(|r| r.settings().input_device).as_deref(),
        Some("")
    );

    // « Délai et mémoire » écrit ses statistiques.
    click_on(&mut sw, "settings-dictation-delay");
    assert_eq!(session.ask(|r| r.settings().dictation_stats), Some(true));
}

#[cfg(feature = "dictation")]
#[gpui::test]
fn the_shortcut_row_copies_the_command(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (_page, mut sw) = open_dictation(&main, &[], cx);
    assert!(
        sw.debug_bounds("settings-shortcut-dictation").is_some(),
        "la commande"
    );
    click_on(&mut sw, "settings-shortcut-dictation-copy");
    let copied = sw.read_from_clipboard().and_then(|item| item.text());
    // Le chemin complet du binaire en cours (Ruling 16, M1).
    let exe = std::env::current_exe().expect("le binaire de l'essai");
    assert_eq!(
        copied,
        Some(dysflow_app::settings::dictation_command(
            Some(&exe),
            cfg!(windows)
        ))
    );
    let copied = copied.unwrap();
    assert!(copied.ends_with(" --dicter"), "{copied}");
    assert!(copied.contains(&*exe.to_string_lossy()), "{copied}");
}

#[cfg(not(feature = "dictation"))]
#[gpui::test]
fn without_the_engine_the_section_stays_unavailable(cx: &mut TestAppContext) {
    let _serial = serial();
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_dictation(&main, &["Micro USB"], cx);
    assert!(!page.read_with(cx, |p, _| p.dictation_live()));
    assert!(
        page.read_with(cx, |p, _| p.microphones().is_empty()),
        "aucun micro n'est énuméré"
    );
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-copy")
        .is_none());
    assert!(sw.debug_bounds("settings-microphone").is_none());
    click_on(&mut sw, "settings-dictation-delay");
    assert!(!page.read_with(cx, |p, _| p.values().unwrap().dictation_stats));
    assert_eq!(session.ask(|r| r.settings().dictation_stats), Some(false));
}

// La ligne « Dicter » et le service du raccourci (`ShortcutService`), avec
// ses doublures : aucune touche du système n'est prise, aucun bus.

/// Le service du raccourci sur `session`, avec `grabber` (la prise
/// directe, `None` sous Wayland) et `portal`, lancé.
fn shortcut_service(
    session: &Arc<Session>,
    grabber: Option<&FakeGrabber>,
    portal: &FakePortal,
    cx: &mut VisualTestContext,
) -> Entity<ShortcutService> {
    // Le service lit les réglages sur le fil du lecteur.
    cx.executor().allow_parking();
    let grabber = grabber.map(|g| Arc::new(g.clone()) as Arc<dyn Grabber>);
    let portal = Arc::new(portal.clone());
    let session = Arc::clone(session);
    let service = cx.update(|_, cx| {
        let requests = cx.new(|_| DictationRequests::new());
        cx.new(|cx| ShortcutService::new(requests, session, grabber, portal, cx))
    });
    cx.run_until_parked();
    service
}

#[cfg(feature = "dictation")]
/// La section Dictée de `System::Other`, la ligne « Dicter » menée par
/// `service`.
fn open_dictation_with(
    main: &Entity<MainWindow>,
    service: &Entity<ShortcutService>,
    cx: &mut VisualTestContext,
) -> (Entity<SettingsPage>, VisualTestContext) {
    let page = main.read_with(cx, |m, _| m.settings().clone());
    let service = service.clone();
    page.update(cx, |p, cx| p.set_shortcut_service(service, cx));
    open_dictation(main, &[], cx)
}

fn field_text(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> String {
    page.read_with(cx, |p, cx| p.shortcut_field_text(Action::Dictate, cx))
}

#[cfg(feature = "dictation")]
fn row_error(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> Option<String> {
    page.read_with(cx, |p, cx| p.shortcut_error_text(Action::Dictate, cx))
}

fn recording(page: &Entity<SettingsPage>, cx: &mut VisualTestContext) -> bool {
    page.read_with(cx, |p, _| p.recording_shortcut())
}

fn hotkey(text: &str) -> Hotkey {
    Hotkey::parse(text).unwrap()
}

/// Les prises tenues : `dictate` pour la dictée, puis les combinaisons par
/// défaut des deux raccourcis du lecteur (reprises après elle).
fn held(dictate: &str) -> Vec<Hotkey> {
    vec![
        hotkey(dictate),
        hotkey("Ctrl+Alt+Space"),
        hotkey("Ctrl+Alt+S"),
    ]
}

#[cfg(feature = "dictation")]
#[gpui::test]
fn the_shortcut_field_records_a_new_combo(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_dictation_with(&main, &service, cx);
    assert_eq!(field_text(&page, &mut sw), "Ctrl+Alt+D");
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-copy")
        .is_none());
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-choose")
        .is_none());

    // Le clic ouvre l'enregistreur : la prise est lâchée, l'appui va au
    // champ et non au système.
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(recording(&page, &mut sw));
    assert_eq!(field_text(&page, &mut sw), "Tapez le raccourci…");
    assert!(grabber.active().is_empty(), "la prise est suspendue");

    sw.simulate_keystrokes("ctrl-shift-space");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert_eq!(grabber.active(), held("Ctrl+Shift+Space"));
    assert_eq!(field_text(&page, &mut sw), "Ctrl+Shift+Space");
    assert_eq!(row_error(&page, &mut sw), None);
    assert_eq!(
        session.ask(|r| r.settings().dictation_shortcut).as_deref(),
        Some("Ctrl+Shift+Space"),
        "la config la garde"
    );
    assert!(settings_open(&main, cx), "la frappe ne ferme rien");
}

#[cfg(feature = "dictation")]
#[gpui::test]
fn a_combo_without_modifier_is_refused_in_the_row(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_dictation_with(&main, &service, cx);

    // Une touche seule (Maj ne compte pas) : refusée, l'enregistreur reste
    // ouvert pour une autre.
    click_on(&mut sw, "settings-shortcut-dictation");
    sw.simulate_keystrokes("shift-k");
    settle(&mut sw);
    assert!(recording(&page, &mut sw));
    assert_eq!(
        row_error(&page, &mut sw),
        Some("Ajoutez Ctrl, Alt ou Super à la touche".into())
    );
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-error")
        .is_some());
    assert!(grabber.active().is_empty());
    assert_eq!(
        session.ask(|r| r.settings().dictation_shortcut).as_deref(),
        Some("Ctrl+Alt+D")
    );

    // Échap : l'ancienne revient, l'erreur part.
    sw.simulate_keystrokes("escape");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
    assert_eq!(row_error(&page, &mut sw), None);

    // Une combinaison prise par une autre app : le message dans la ligne,
    // l'ancienne reste active.
    let taken = hotkey("Ctrl+Alt+K");
    grabber.take(taken);
    click_on(&mut sw, "settings-shortcut-dictation");
    sw.simulate_keystrokes("ctrl-alt-k");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
    assert_eq!(field_text(&page, &mut sw), "Ctrl+Alt+D");
    assert_eq!(
        row_error(&page, &mut sw),
        Some("Ce raccourci est déjà pris par une autre app : choisissez-en un autre".into())
    );
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-error")
        .is_some());
    // Dans la langue du moment, pas dans celle de l'échec.
    set_ui_lang(UiLang::En);
    assert_eq!(
        row_error(&page, &mut sw),
        Some("This shortcut is already used by another app: choose another one".into())
    );
}

#[cfg(feature = "dictation")]
#[gpui::test]
fn escape_cancels_the_recording(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_dictation_with(&main, &service, cx);
    // La fenêtre des réglages au premier plan, comme quand on y tape : GPUI
    // ne dit la perte du focus que d'une fenêtre active.
    sw.update(|window, _| window.activate_window());
    settle(&mut sw);

    // Tab atteint le champ, Entrée ouvre l'enregistreur.
    let focus = page.read_with(&sw, |p, _| p.shortcut_focus(Action::Dictate).clone());
    let mut reached = false;
    for _ in 0..40 {
        if sw.update(|window, _| focus.is_focused(window)) {
            reached = true;
            break;
        }
        sw.simulate_keystrokes("tab");
        draw(&mut sw);
    }
    assert!(reached, "Tab atteint le champ du raccourci");
    sw.simulate_keystrokes("enter");
    settle(&mut sw);
    assert!(recording(&page, &mut sw), "Entrée ouvre l'enregistreur");
    assert!(grabber.active().is_empty());

    // Échap annule, sans fermer la fenêtre : rien ne change.
    sw.simulate_keystrokes("escape");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert!(settings_open(&main, cx), "Échap ne ferme pas les réglages");
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
    assert_eq!(field_text(&page, &mut sw), "Ctrl+Alt+D");
    assert_eq!(
        session.ask(|r| r.settings().dictation_shortcut).as_deref(),
        Some("Ctrl+Alt+D")
    );

    // Espace l'ouvre aussi ; la perte du focus l'annule.
    sw.simulate_keystrokes("space");
    settle(&mut sw);
    assert!(recording(&page, &mut sw), "Espace ouvre l'enregistreur");
    assert!(grabber.active().is_empty());
    let sidebar = page.read_with(&sw, |p, _| p.sidebar_focus().clone());
    sw.update(|window, cx| sidebar.focus(window, cx));
    settle(&mut sw);
    assert!(!recording(&page, &mut sw), "la perte du focus annule");
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
}

/// L'enregistreur se ferme et la prise revient quoi qui prenne le focus :
/// Tab, la fenêtre fermée, et la perte du focus dans une fenêtre des
/// réglages rouverte (la page survit à sa fenêtre).
#[cfg(feature = "dictation")]
#[gpui::test]
fn leaving_the_field_ends_the_recording_even_after_reopening(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_dictation_with(&main, &service, cx);
    sw.update(|window, _| window.activate_window());
    settle(&mut sw);

    // Tab pendant l'enregistrement : le focus part, la prise revient.
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(recording(&page, &mut sw));
    assert!(grabber.active().is_empty());
    sw.simulate_keystrokes("tab");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw), "Tab annule");
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));

    // La fenêtre fermée pendant l'enregistrement : la prise revient.
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(recording(&page, &mut sw));
    assert!(sw.simulate_close(), "la fenêtre se ferme");
    settle(cx);
    assert!(!settings_open(&main, cx));
    assert!(!recording(&page, &mut sw), "la fermeture annule");
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));

    // Rouverte : la perte du focus annule encore, dans la nouvelle fenêtre.
    let (page, mut sw) = open_settings(&main, cx);
    tall(&mut sw);
    sw.update(|window, _| window.activate_window());
    settle(&mut sw);
    assert_eq!(page.read_with(&sw, |p, _| p.section()), Section::Dictee);
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(recording(&page, &mut sw));
    assert!(grabber.active().is_empty());
    let sidebar = page.read_with(&sw, |p, _| p.sidebar_focus().clone());
    sw.update(|window, cx| sidebar.focus(window, cx));
    settle(&mut sw);
    assert!(
        !recording(&page, &mut sw),
        "la perte du focus annule après réouverture"
    );
    assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
}

/// Alt+Tab pendant l'enregistrement : la fenêtre des réglages n'est plus
/// active, le focus y reste ; l'enregistreur se ferme quand même et la
/// prise revient, sinon le raccourci resterait lâché dans les autres apps.
/// La dictée montrée active par la fixture : l'essai tourne aussi sans le
/// moteur.
#[gpui::test]
fn leaving_the_window_ends_the_recording(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, cx| {
        p.set_dictation_live_fixture(true);
        p.set_shortcut_service(service.clone(), cx);
    });
    let (page, mut sw) = open_dictation(&main, &[], cx);
    for round in 1..=2 {
        sw.update(|window, _| window.activate_window());
        settle(&mut sw);
        click_on(&mut sw, "settings-shortcut-dictation");
        assert!(recording(&page, &mut sw), "tour {round}");
        assert!(grabber.active().is_empty(), "la prise est suspendue");
        // Vérifié aussitôt, avant `settle`. Sur la plateforme de test, le
        // rendu suit tout de suite la désactivation (refresh, puis
        // flush_effects dessine) : la perte du focus suffirait ici.
        // L'observateur de l'activation compte sur les vrais systèmes, où
        // refresh ne fait que demander une image, que la fenêtre quittée
        // peut ne pas recevoir.
        sw.deactivate_window();
        assert!(
            !recording(&page, &mut sw),
            "la fenêtre quittée annule (tour {round})"
        );
        settle(&mut sw);
        assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
        assert_eq!(field_text(&page, &mut sw), "Ctrl+Alt+D");
    }
}

// Le portail n'existe pas sous Windows (la prise directe tient le raccourci).
#[cfg(all(feature = "dictation", not(windows)))]
#[gpui::test]
fn the_portal_row_opens_the_desktop_window(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    // Rien de lié : la fenêtre du bureau s'est ouverte une fois au
    // lancement, refusée ; la ligne dit « Aucun ».
    let portal = FakePortal::with_trigger(None);
    portal.choose_gives(None);
    let service = shortcut_service(&session, None, &portal, cx);
    let (page, mut sw) = open_dictation_with(&main, &service, cx);
    assert_eq!(portal.chosen(), 1);
    assert_eq!(field_text(&page, &mut sw), "Aucun");
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-copy")
        .is_none());

    // Le bouton la rouvre ; refusée encore, rien ne change.
    click_on(&mut sw, "settings-shortcut-dictation-choose");
    assert_eq!(portal.chosen(), 2);
    assert_eq!(field_text(&page, &mut sw), "Aucun");
    // Acceptée : le raccourci que le bureau a lié.
    portal.choose_gives(Some("Ctrl+Alt+K"));
    click_on(&mut sw, "settings-shortcut-dictation-choose");
    assert_eq!(portal.chosen(), 3);
    assert_eq!(field_text(&page, &mut sw), "Ctrl+Alt+K");
    // Le champ ne s'enregistre pas : c'est le bureau qui garde le raccourci.
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(!recording(&page, &mut sw));
}

/// Sans service (le Mac, les essais), ou avec la commande, la ligne
/// d'aujourd'hui : la commande à copier avec le moteur, grisée sans lui.
#[gpui::test]
fn without_the_service_the_row_keeps_the_command(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let (page, mut sw) = open_dictation(&main, &[], cx);
    let live = cfg!(feature = "dictation");
    assert_eq!(
        sw.debug_bounds("settings-shortcut-dictation-copy")
            .is_some(),
        live
    );
    assert!(sw.debug_bounds("settings-shortcut-dictation").is_some());
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-choose")
        .is_none());
    assert_eq!(
        field_text(&page, &mut sw),
        if live {
            "dysflow-app --dicter"
        } else {
            "Ctrl+Alt+D"
        }
    );
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(!recording(&page, &mut sw));

    // Avec le service de la commande (ni portail ni prise) : la même ligne.
    let service = shortcut_service(&session, None, &FakePortal::absent(), &mut sw);
    page.update(&mut sw, |p, cx| p.set_shortcut_service(service, cx));
    settle(&mut sw);
    assert_eq!(
        sw.debug_bounds("settings-shortcut-dictation-copy")
            .is_some(),
        live
    );
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-choose")
        .is_none());

    // Sans le moteur, même la prise directe laisse la ligne grisée : le
    // champ ne s'ouvre pas, la prise reste.
    if !live {
        let grabber = FakeGrabber::new();
        let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), &mut sw);
        page.update(&mut sw, |p, cx| p.set_shortcut_service(service, cx));
        settle(&mut sw);
        assert!(sw
            .debug_bounds("settings-shortcut-dictation-copy")
            .is_none());
        assert_eq!(field_text(&page, &mut sw), "Ctrl+Alt+D");
        click_on(&mut sw, "settings-shortcut-dictation");
        assert!(!recording(&page, &mut sw));
        assert_eq!(grabber.active(), held("Ctrl+Alt+D"));
    }
}

/// Sous Hyprland, avec le portail : la ligne « Dicter » montre la liaison à
/// ajouter à la config (sa syntaxe), un bouton la copie dans le
/// presse-papiers (celui de la plateforme de test), et l'aide dit de
/// recharger Hyprland. Plus de bouton de la fenêtre du bureau : Hyprland
/// n'en ouvre pas. Sans le moteur, le banc la montre par la fixture.
// Sous Windows, la prise directe tient le raccourci : jamais le portail,
// donc jamais la ligne de Hyprland.
#[cfg(not(windows))]
#[gpui::test]
fn under_hyprland_the_row_shows_the_line_to_copy(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let portal = FakePortal::with_trigger(None)
        .lists_session_only()
        .on_hyprland(HyprSyntax::Classic);
    let service = shortcut_service(&session, None, &portal, cx);
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, cx| {
        p.set_dictation_live_fixture(true);
        p.set_shortcut_service(service, cx);
    });
    let (page, mut sw) = open_dictation(&main, &[], cx);
    let line = "bind = CTRL ALT, D, global, org.koumalabs.Dysflow:dicter";
    assert_eq!(field_text(&page, &mut sw), line);
    assert!(sw.debug_bounds("settings-shortcut-dictation").is_some());
    assert!(sw
        .debug_bounds("settings-shortcut-dictation-choose")
        .is_none());
    assert_eq!(
        SettingsPage::dictation_hyprland_detail(),
        "Hyprland relie les touches dans sa configuration : ajoutez cette ligne, puis rechargez Hyprland."
    );
    click_on(&mut sw, "settings-shortcut-dictation-copy");
    assert_eq!(
        sw.read_from_clipboard().and_then(|item| item.text()),
        Some(line.to_string())
    );
    // Le champ ne s'enregistre pas : la combinaison vit dans la config de
    // Hyprland.
    click_on(&mut sw, "settings-shortcut-dictation");
    assert!(!recording(&page, &mut sw));
    set_ui_lang(UiLang::En);
    assert_eq!(
        SettingsPage::dictation_hyprland_detail(),
        "Hyprland binds keys in its configuration: add this line, then reload Hyprland."
    );
}

// Les lignes des deux raccourcis du lecteur : celle de la dictée,
// paramétrée par l'action. Elles ne dépendent pas du moteur de la dictée.

/// La section Raccourcis de `System::Other`, menée par `service` s'il est
/// donné.
fn open_shortcuts(
    main: &Entity<MainWindow>,
    service: Option<&Entity<ShortcutService>>,
    cx: &mut VisualTestContext,
) -> (Entity<SettingsPage>, VisualTestContext) {
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, cx| {
        p.set_system(System::Other);
        if let Some(service) = service {
            p.set_shortcut_service(service.clone(), cx);
        }
    });
    let (page, mut sw) = open_settings(main, cx);
    page.update(cx, |p, cx| p.select(Section::Raccourcis, cx));
    tall(&mut sw);
    (page, sw)
}

fn action_text(page: &Entity<SettingsPage>, action: Action, cx: &mut VisualTestContext) -> String {
    page.read_with(cx, |p, cx| p.shortcut_field_text(action, cx))
}

fn action_error(
    page: &Entity<SettingsPage>,
    action: Action,
    cx: &mut VisualTestContext,
) -> Option<String> {
    page.read_with(cx, |p, cx| p.shortcut_error_text(action, cx))
}

#[gpui::test]
fn the_read_row_records_a_new_combo(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_shortcuts(&main, Some(&service), cx);
    assert_eq!(
        action_text(&page, Action::ReadSelection, &mut sw),
        "Ctrl+Alt+Space"
    );
    assert_eq!(
        action_text(&page, Action::ToggleReader, &mut sw),
        "Ctrl+Alt+S"
    );
    assert!(sw.debug_bounds("settings-shortcut-read-copy").is_none());

    click_on(&mut sw, "settings-shortcut-read");
    assert!(recording(&page, &mut sw));
    assert_eq!(
        action_text(&page, Action::ReadSelection, &mut sw),
        "Tapez le raccourci…"
    );
    // Les autres lignes ne s'ouvrent pas avec elle.
    assert_eq!(
        action_text(&page, Action::ToggleReader, &mut sw),
        "Ctrl+Alt+S"
    );
    assert!(grabber.active().is_empty(), "les prises sont suspendues");

    sw.simulate_keystrokes("ctrl-alt-l");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert_eq!(
        action_text(&page, Action::ReadSelection, &mut sw),
        "Ctrl+Alt+L"
    );
    assert_eq!(action_error(&page, Action::ReadSelection, &mut sw), None);
    assert_eq!(
        session.ask(|r| r.settings().read_shortcut).as_deref(),
        Some("Ctrl+Alt+L"),
        "la config la garde"
    );
    let active = grabber.active();
    assert_eq!(active.len(), 3, "les trois prises reviennent : {active:?}");
    assert!(active.contains(&hotkey("Ctrl+Alt+L")));
    assert!(!active.contains(&hotkey("Ctrl+Alt+Space")));
    assert_eq!(
        session.ask(|r| r.settings().dictation_shortcut).as_deref(),
        Some("Ctrl+Alt+D"),
        "la dictée garde la sienne"
    );

    // La ligne du lecteur s'enregistre de même.
    click_on(&mut sw, "settings-shortcut-reader");
    sw.simulate_keystrokes("ctrl-alt-r");
    settle(&mut sw);
    assert_eq!(
        action_text(&page, Action::ToggleReader, &mut sw),
        "Ctrl+Alt+R"
    );
    assert_eq!(
        session.ask(|r| r.settings().reader_shortcut).as_deref(),
        Some("Ctrl+Alt+R")
    );
    assert!(settings_open(&main, cx), "la frappe ne ferme rien");
}

#[gpui::test]
fn a_duplicate_combo_is_said_on_its_row(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_shortcuts(&main, Some(&service), cx);

    // La combinaison de la dictée tapée dans « Lire la sélection » : refusée
    // sur sa ligne, l'ancienne reste.
    click_on(&mut sw, "settings-shortcut-read");
    sw.simulate_keystrokes("ctrl-alt-d");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert_eq!(
        action_error(&page, Action::ReadSelection, &mut sw),
        Some("Déjà pris par « Dicter » dans Dysflow".into())
    );
    assert!(sw.debug_bounds("settings-shortcut-read-error").is_some());
    assert!(sw.debug_bounds("settings-shortcut-reader-error").is_none());
    assert_eq!(action_error(&page, Action::Dictate, &mut sw), None);
    assert_eq!(
        action_text(&page, Action::ReadSelection, &mut sw),
        "Ctrl+Alt+Space"
    );
    assert_eq!(
        session.ask(|r| r.settings().read_shortcut).as_deref(),
        Some("Ctrl+Alt+Space")
    );
    // Les trois prises reviennent (celle de la ligne refusée en dernier).
    let active = grabber.active();
    assert_eq!(active.len(), 3, "{active:?}");
    assert!(
        held("Ctrl+Alt+D").iter().all(|c| active.contains(c)),
        "{active:?}"
    );
}

/// Sous Windows et X11 (la prise directe), avec le portail ou la commande,
/// aucune ligne de raccourci n'est grisée « pas encore disponible » ; sur le
/// Mac, elles le restent. La dictée montrée active par la fixture (une
/// version livrée a le moteur) ; les deux du lecteur n'en dépendent pas.
#[gpui::test]
fn no_shortcut_row_is_unavailable_outside_the_mac(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let whys = [
        "settings-shortcut-dictation-why",
        "settings-shortcut-read-why",
        "settings-shortcut-reader-why",
    ];
    let page = main.read_with(cx, |m, _| m.settings().clone());
    page.update(cx, |p, _| p.set_system(System::Mac));
    let (page, mut sw) = open_settings(&main, cx);
    page.update(&mut sw, |p, cx| p.select(Section::Raccourcis, cx));
    tall(&mut sw);
    settle(&mut sw);
    for why in whys {
        assert!(sw.debug_bounds(why).is_some(), "{why} grisée sur le Mac");
    }
    assert!(sw.simulate_close());
    settle(cx);

    page.update(cx, |p, _| p.set_dictation_live_fixture(true));
    // Sans service : la commande de chaque action, à copier.
    let (page, mut sw) = open_shortcuts(&main, None, cx);
    settle(&mut sw);
    for why in whys {
        assert!(sw.debug_bounds(why).is_none(), "{why} sans service");
    }
    assert_eq!(
        action_text(&page, Action::ReadSelection, &mut sw),
        "dysflow-app --lire"
    );
    assert_eq!(
        action_text(&page, Action::ToggleReader, &mut sw),
        "dysflow-app --lecteur"
    );
    click_on(&mut sw, "settings-shortcut-reader-copy");
    let copied = sw
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap();
    let exe = std::env::current_exe().expect("le binaire de l'essai");
    assert!(copied.ends_with(" --lecteur"), "{copied}");
    assert!(copied.contains(&*exe.to_string_lossy()), "{copied}");
    click_on(&mut sw, "settings-shortcut-read-copy");
    let copied = sw
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap();
    assert!(copied.ends_with(" --lire"), "{copied}");

    // La prise directe (Windows, X11).
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), &mut sw);
    page.update(&mut sw, |p, cx| p.set_shortcut_service(service, cx));
    settle(&mut sw);
    for why in whys {
        assert!(sw.debug_bounds(why).is_none(), "{why} avec la prise");
    }

    // Le portail : un bouton par ligne, qui ouvre la fenêtre du bureau pour
    // son action. Il n'existe pas sous Windows.
    #[cfg(not(windows))]
    {
        let portal = FakePortal::with_trigger(None);
        portal.choose_gives(None);
        let service = shortcut_service(&session, None, &portal, &mut sw);
        page.update(&mut sw, |p, cx| p.set_shortcut_service(service, cx));
        settle(&mut sw);
        for why in whys {
            assert!(sw.debug_bounds(why).is_none(), "{why} avec le portail");
        }
        assert_eq!(action_text(&page, Action::ReadSelection, &mut sw), "Aucun");
        let before = portal.chosen();
        click_on(&mut sw, "settings-shortcut-reader-choose");
        assert_eq!(portal.chosen(), before + 1);
    }
}

/// Pendant l'enregistrement d'une ligne, un clic sur le champ d'une autre
/// l'ouvre aussitôt : l'enregistreur passe d'une ligne à l'autre, les prises
/// restent lâchées, aucune n'est reprise entre les deux.
#[gpui::test]
fn clicking_another_row_moves_the_recorder(cx: &mut TestAppContext) {
    let _serial = serial();
    let _lang = LangGuard::keep();
    set_ui_lang(UiLang::Fr);
    let session = session();
    let (main, cx) = window(cx, &session);
    let grabber = FakeGrabber::new();
    let service = shortcut_service(&session, Some(&grabber), &FakePortal::absent(), cx);
    let (page, mut sw) = open_shortcuts(&main, Some(&service), cx);
    sw.update(|window, _| window.activate_window());
    settle(&mut sw);

    click_on(&mut sw, "settings-shortcut-read");
    assert!(grabber.active().is_empty());
    let grabs = grabber.grabs();
    click_on(&mut sw, "settings-shortcut-reader");
    assert!(recording(&page, &mut sw));
    assert_eq!(
        action_text(&page, Action::ToggleReader, &mut sw),
        "Tapez le raccourci…"
    );
    assert_eq!(
        action_text(&page, Action::ReadSelection, &mut sw),
        "Ctrl+Alt+Space"
    );
    assert!(grabber.active().is_empty(), "les prises restent lâchées");
    assert_eq!(grabber.grabs(), grabs, "aucune reprise entre les deux");

    // La frappe va à la ligne ouverte en dernier.
    sw.simulate_keystrokes("ctrl-alt-r");
    settle(&mut sw);
    assert!(!recording(&page, &mut sw));
    assert_eq!(
        session.ask(|r| r.settings().reader_shortcut).as_deref(),
        Some("Ctrl+Alt+R")
    );
    assert_eq!(
        session.ask(|r| r.settings().read_shortcut).as_deref(),
        Some("Ctrl+Alt+Space")
    );
    assert_eq!(grabber.active().len(), 3);
}

/// Le lecteur d'écran distingue les trois lignes : leurs textes visibles
/// sont les mêmes (« Copier la commande »…), leurs noms disent l'action.
#[test]
fn each_shortcut_row_has_its_own_accessible_names() {
    let _serial = serial();
    let _lang = LangGuard::keep();
    for lang in [UiLang::Fr, UiLang::En] {
        set_ui_lang(lang);
        let names = Action::ALL.map(SettingsPage::shortcut_names);
        let parts: [fn(&ShortcutNames) -> &'static str; 5] = [
            |n| n.field,
            |n| n.copy_command,
            |n| n.choose,
            |n| n.copy_line,
            |n| n.line,
        ];
        for field in parts {
            let [a, b, c] = names.each_ref().map(field);
            assert!(a != b && b != c && a != c, "{a} / {b} / {c}");
        }
    }
    set_ui_lang(UiLang::Fr);
    let read = SettingsPage::shortcut_names(Action::ReadSelection);
    assert_eq!(read.field, "Raccourci de la lecture de la sélection");
    assert_eq!(
        read.copy_command,
        "Copier la commande de la lecture de la sélection"
    );
    assert_eq!(
        SettingsPage::shortcut_names(Action::Dictate).field,
        "Raccourci de la dictée",
        "inchangé pour la dictée"
    );
    set_ui_lang(UiLang::En);
    assert_eq!(
        SettingsPage::shortcut_names(Action::ToggleReader).copy_command,
        "Copy the reader command"
    );
}
