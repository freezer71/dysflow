//! Le banc de captures « Felt », côté GPUI : chaque scène de
//! `scripts/captures-felt.sh` en PNG, à comparer à la même scène de l'app
//! Mac (`macos/Tests/FeltCapturesTests.swift`).
//!
//! Sans fenêtre : `gpui::HeadlessAppContext` (la plateforme de test de GPUI,
//! horloge simulée), le vrai système de texte du Mac (`AppleTextSystem`,
//! CoreText) et le rendu Metal hors écran (`current_headless_renderer`),
//! à l'échelle 2 de la fenêtre de test. Le lecteur est muet
//! (`silent_reader`) : ni son, ni modèle, ni fichier de l'utilisateur
//! (feature `test-paths` du cœur).
//!
//! Sans `DYSFLOW_CAPTURES_DIR` (le dossier de sortie), rien ne se fait :
//! `cargo test` passe dessus. Un `main` à lui (`harness = false`) : tout se
//! joue sur le fil principal, une capture après l'autre.

//!
//! Le Mac seulement : ailleurs, ni CoreText ni l'app Mac à comparer.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("captures : macOS seulement");
}

#[cfg(target_os = "macos")]
fn main() {
    banc::main();
}

#[cfg(target_os = "macos")]
mod banc {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use dysflow::config::Theme;
    use dysflow::i18n::{set_ui_lang, UiLang};
    use dysflow::reader::build::silent_reader;
    use dysflow::reader::command::Command;
    use dysflow::reader::handle::{ReaderHandle, Request};
    use dysflow::reader::library::LibraryVoice;
    use dysflow::reader::settings::VoiceModel;
    use dysflow::reader::view::Snapshot;
    use dysflow_app::desktop::{self, Prefs};
    use dysflow_app::dictation::flow::{Phase, Transcript};
    use dysflow_app::dictation::pill::{self, PillStats, PillView};
    use dysflow_app::dictation::DictationRequests;
    use dysflow_app::hotkey::hyprland::HyprSyntax;
    use dysflow_app::hotkey::portal::FakePortal;
    use dysflow_app::hotkey::service::ShortcutService;
    use dysflow_app::hotkey::{FakeGrabber, Grabber};
    use dysflow_app::session::Session;
    use dysflow_app::settings::sheets::SheetKind;
    use dysflow_app::settings::{Catalog, Section, SettingsPage, SettingsWindow, System};
    use dysflow_app::window::MainWindow;
    use gpui::{
        px, size, AnyWindowHandle, AppContext, Entity, HeadlessAppContext, Keystroke, Pixels, Size,
        Styled,
    };

    /// Le dossier de sortie, donné par le script.
    const OUTPUT: &str = "DYSFLOW_CAPTURES_DIR";
    /// La taille du lecteur à l'ouverture (`frame::initial_bounds`, au plus
    /// 760 × 560), la même que côté Mac.
    const READER: (f32, f32) = (760.0, 560.0);
    /// La fenêtre des réglages du Mac (`ReglagesView.idealWidth/idealHeight`),
    /// rendue seule, comme côté Mac.
    const SETTINGS: (f32, f32) = dysflow_app::settings::WINDOW_SIZE;
    /// Une feuille des réglages, seule (`VoiceLibrarySheet`, 760 × 680).
    const SHEET: (f32, f32) = dysflow_app::settings::sheets::SHEET_SIZE;
    /// Le 12e mot du texte (indice global 11) : la pause de `lecture-en-cours`.
    const PAUSED_WORD: usize = 11;
    /// La recherche de `recherche` : trois phrases la contiennent (« 1 / 3 »),
    /// comme côté Mac (`FeltCapturesTests.searchQuery`).
    /// Elle s'écrit lettre à lettre, entre « / » et Entrée.
    const SEARCH_KEYS: [&str; 4] = ["/", "p", "a", "enter"];
    /// Le texte dicté des scènes de la pilule : l'arrêté, puis le
    /// provisoire (le même côté Mac).
    const DICTATED: (&str, &str) = (
        "Les monades permettent d'enchaîner des calculs",
        "qui portent un contexte",
    );

    #[derive(Clone, Copy)]
    enum Variant {
        Clair,
        Sombre,
        Contraste,
    }

    impl Variant {
        const ALL: [Variant; 3] = [Variant::Clair, Variant::Sombre, Variant::Contraste];

        fn name(self) -> &'static str {
            match self {
                Variant::Clair => "clair",
                Variant::Sombre => "sombre",
                Variant::Contraste => "contraste",
            }
        }

        /// Le thème imposé, et « Augmenter le contraste » pour la troisième.
        fn theme(self) -> Theme {
            match self {
                Variant::Sombre => Theme::Dark,
                Variant::Clair | Variant::Contraste => Theme::Light,
            }
        }

        fn increase_contrast(self) -> bool {
            matches!(self, Variant::Contraste)
        }
    }

    #[derive(Clone, Copy)]
    enum Scene {
        Repos,
        EnCours,
        Vide,
        /// Le sommaire ouvert (t).
        Sommaire,
        /// La recherche validée (/, la requête, Entrée) : « 1 / 3 ».
        Recherche,
        /// L'aide des raccourcis (?).
        Aide,
        /// L'éditeur ouvert sur le texte (e).
        Edition,
        /// La fenêtre des réglages seule, sur une section.
        Reglages(Section),
        /// Une feuille des réglages seule.
        Feuille(SheetKind),
        /// La section Dictée de Linux et de Windows, la ligne « Dicter »
        /// sur la prise directe de `Ctrl+Alt+D` (GPUI seulement : le Mac
        /// garde sa ligne).
        ReglagesDicteeRaccourci,
        /// La même ligne sous Hyprland (le portail, config classique) : la
        /// liaison à ajouter à la config, et « Copier la ligne » (GPUI
        /// seulement).
        ReglagesDicteeHyprland,
        /// La pilule de la dictée seule, à la taille de sa fenêtre : en
        /// écoute (le texte arrêté et le provisoire), pendant l'installation
        /// de la langue, et le texte gardé avec « Copier » (GPUI seulement :
        /// le Mac colle toujours).
        DicteeEcoute,
        DicteeInstallation,
        DicteeCopier,
    }

    impl Scene {
        fn all() -> Vec<Scene> {
            let mut all = vec![
                Scene::Repos,
                Scene::EnCours,
                Scene::Vide,
                Scene::Sommaire,
                Scene::Recherche,
                Scene::Aide,
                Scene::Edition,
            ];
            all.extend(Section::ALL.into_iter().map(Scene::Reglages));
            all.push(Scene::Feuille(SheetKind::Voices));
            all.push(Scene::Feuille(SheetKind::Models));
            all.push(Scene::ReglagesDicteeRaccourci);
            all.push(Scene::ReglagesDicteeHyprland);
            all.extend([
                Scene::DicteeEcoute,
                Scene::DicteeInstallation,
                Scene::DicteeCopier,
            ]);
            all
        }

        fn name(self) -> String {
            match self {
                Scene::Repos => "lecture-repos".into(),
                Scene::EnCours => "lecture-en-cours".into(),
                Scene::Vide => "vide".into(),
                Scene::Sommaire => "sommaire".into(),
                Scene::Recherche => "recherche".into(),
                Scene::Aide => "aide".into(),
                Scene::Edition => "edition".into(),
                Scene::Reglages(section) => format!("reglages-{}", section.id()),
                Scene::Feuille(SheetKind::Voices) => "reglages-bibliotheque-voix".into(),
                Scene::Feuille(SheetKind::Models) => "reglages-bibliotheque-modeles".into(),
                Scene::ReglagesDicteeRaccourci => "reglages-dictee-raccourci".into(),
                Scene::ReglagesDicteeHyprland => "reglages-dictee-hyprland".into(),
                Scene::DicteeEcoute => "dictee-ecoute".into(),
                Scene::DicteeInstallation => "dictee-installation".into(),
                Scene::DicteeCopier => "dictee-copier".into(),
            }
        }

        fn size(self) -> Size<Pixels> {
            if self.is_dictation() {
                return pill::WINDOW;
            }
            let (w, h) = match self {
                Scene::Reglages(_)
                | Scene::ReglagesDicteeRaccourci
                | Scene::ReglagesDicteeHyprland => SETTINGS,
                Scene::Feuille(_) => SHEET,
                _ => READER,
            };
            size(px(w), px(h))
        }

        fn is_dictation(self) -> bool {
            matches!(
                self,
                Scene::DicteeEcoute | Scene::DicteeInstallation | Scene::DicteeCopier
            )
        }

        /// Ce que la marche montre dans la pilule, comme la doublure du
        /// moteur côté Mac (`FeltCapturesTests.testDictationScenes`).
        fn pill(self) -> (Phase, Transcript, PillStats) {
            let stats = PillStats {
                model: Some(pill::model_label("Parakeet v3 · int8")),
                load_time: Some(Duration::from_millis(1400)),
                loading: false,
                latency: Some(Duration::from_millis(120)),
                memory: Some(506_000_000),
                show_stats: true,
            };
            let transcript = Transcript {
                committed: DICTATED.0.into(),
                pending: DICTATED.1.into(),
            };
            match self {
                Scene::DicteeInstallation => (
                    Phase::Preparing {
                        download: Some(0.42),
                    },
                    Transcript::default(),
                    PillStats {
                        load_time: None,
                        latency: None,
                        memory: None,
                        ..stats
                    },
                ),
                Scene::DicteeCopier => {
                    let text = transcript.text();
                    (Phase::Holding(text), transcript, stats)
                }
                _ => (Phase::Listening, transcript, stats),
            }
        }

        fn has_text(self) -> bool {
            matches!(
                self,
                Scene::Repos
                    | Scene::EnCours
                    | Scene::Sommaire
                    | Scene::Recherche
                    | Scene::Aide
                    | Scene::Edition
            )
        }

        /// Les touches qui ouvrent la surface de la scène, une à une.
        fn keys(self) -> &'static [&'static str] {
            match self {
                Scene::Sommaire => &["t"],
                Scene::Recherche => &SEARCH_KEYS,
                Scene::Aide => &["shift-/->?"],
                Scene::Edition => &["e"],
                _ => &[],
            }
        }
    }

    /// Un modèle du catalogue, comme `VoiceModel.sample` côté Mac
    /// (`Samples.swift`) : « français, anglais · int8 ».
    fn sample(
        id: &str,
        name: &str,
        bytes: u64,
        kind: &str,
        installed: bool,
        active: bool,
    ) -> VoiceModel {
        VoiceModel {
            id: id.into(),
            name: name.into(),
            bytes,
            installed,
            active,
            recommended: false,
            summary: "Rapide et léger.".into(),
            family: "kokoro".into(),
            precision: "int8".into(),
            languages_label: "français, anglais".into(),
            languages: vec!["fr".into(), "en".into()],
            pace: String::new(),
            voices_label: String::new(),
            licenses: String::new(),
            kind: kind.into(),
            disk_bytes: if installed { bytes } else { 0 },
            system: false,
            has_files: installed,
        }
    }

    /// La table des modèles de `CaptureReader` (`FeltCapturesTests.swift`) :
    /// ni le disque, ni les modèles installés sur ce Mac.
    fn catalog() -> Catalog {
        Catalog {
            models: vec![
                sample(
                    "kokoro_82m_mlx",
                    "Kokoro",
                    342_264_783,
                    "speech",
                    true,
                    true,
                ),
                sample(
                    "qwen3_tts_mlx",
                    "Qwen3-TTS",
                    1_200_000_000,
                    "speech",
                    false,
                    false,
                ),
                sample(
                    "parakeet_tdt_v3",
                    "Parakeet v3",
                    640_000_000,
                    "dictation",
                    true,
                    false,
                ),
                sample(
                    "whisper_tiny_4bit",
                    "Whisper tiny",
                    40_000_000,
                    "dictation",
                    false,
                    false,
                ),
            ],
            used: 982_264_783,
            free: Some(120_000_000_000),
        }
    }

    /// Les voix de la bibliothèque, fixes (pas celles de ce Mac).
    fn library() -> Vec<LibraryVoice> {
        let voice = |model: &str,
                     label: &str,
                     id: &str,
                     accent: &str,
                     gender: &str,
                     recommended,
                     active| LibraryVoice {
            model_id: if model == "macOS" {
                "system".into()
            } else {
                "kokoro_82m_mlx".into()
            },
            model_label: model.into(),
            voice_id: id.into(),
            label: label.into(),
            language: "fr".into(),
            accent: accent.into(),
            gender: gender.into(),
            locale: String::new(),
            recommended,
            model_active: model == "Kokoro",
            active,
        };
        vec![
            voice(
                "Kokoro",
                "ff_siwis",
                "ff_siwis",
                "française",
                "femme",
                true,
                true,
            ),
            voice(
                "Kokoro",
                "af_heart",
                "af_heart",
                "américaine",
                "femme",
                false,
                false,
            ),
            voice(
                "Kokoro",
                "am_fenrir",
                "am_fenrir",
                "américaine",
                "homme",
                false,
                false,
            ),
            voice(
                "Kokoro",
                "bf_emma",
                "bf_emma",
                "britannique",
                "femme",
                false,
                false,
            ),
            voice(
                "macOS",
                "Voix par défaut de macOS",
                "",
                "française",
                "",
                false,
                false,
            ),
            voice("macOS", "Thomas", "Thomas", "française", "", false, false),
        ]
    }

    pub fn main() {
        let Some(dir) = std::env::var_os(OUTPUT).filter(|d| !d.is_empty()) else {
            println!("captures : {OUTPUT} absent, rien à capturer (voir scripts/captures-felt.sh)");
            return;
        };
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("le dossier des captures");
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/felt-captures.md"),
        )
        .expect("le texte de démonstration (tests/fixtures/felt-captures.md)");
        // Les tests du Mac tournent en français.
        set_ui_lang(UiLang::Fr);

        let mut failures = Vec::new();
        for scene in Scene::all() {
            for variant in Variant::ALL {
                let name = format!("{}-{}", scene.name(), variant.name());
                match capture(scene, variant, &text, &dir.join(format!("{name}.png"))) {
                    Ok(()) => println!("captures : {name}.png"),
                    Err(err) => {
                        eprintln!("captures : {name} : {err:#}");
                        failures.push(name);
                    }
                }
            }
        }
        if !failures.is_empty() {
            eprintln!("captures : en échec : {}", failures.join(", "));
            std::process::exit(1);
        }
    }

    fn capture(scene: Scene, variant: Variant, text: &str, path: &Path) -> anyhow::Result<()> {
        let session = Arc::new(Session::new(ReaderHandle::spawn(silent_reader)));
        if scene.has_text() {
            session.send(Request::OpenText {
                markdown: text.into(),
                source: "captures".into(),
            });
            wait_for(&session, "le texte", |s| s.has_document && s.revision >= 1)?;
        }
        if let Scene::EnCours = scene {
            let doc = session.document();
            let (sentence, word) = doc
                .blocks
                .iter()
                .flat_map(|b| &b.sentences)
                .find_map(|s| {
                    s.words
                        .iter()
                        .position(|w| w.index == PAUSED_WORD)
                        .map(|i| (s.id, i))
                })
                .ok_or_else(|| anyhow::anyhow!("le texte a moins de {} mots", PAUSED_WORD + 1))?;
            session.send(Request::Command(Command::SeekToWord { sentence, word }));
            wait_for(&session, "la pause au 12e mot", |s| {
                s.word == Some(PAUSED_WORD) && !s.playing
            })?;
        }

        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(dysflow_app::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|cx| {
            dysflow_app::init(cx, variant.theme());
            // Le contraste du système, posé comme le ferait `desktop::refresh`,
            // sans lire NSWorkspace.
            desktop::apply(
                Prefs {
                    increase_contrast: variant.increase_contrast(),
                    reduce_motion: false,
                },
                cx,
            );
        });

        if let Scene::Reglages(_)
        | Scene::Feuille(_)
        | Scene::ReglagesDicteeRaccourci
        | Scene::ReglagesDicteeHyprland = scene
        {
            return capture_settings(&mut cx, scene, session, path);
        }
        if scene.is_dictation() {
            return capture_pill(&mut cx, scene, path);
        }

        let slot: Rc<RefCell<Option<Entity<MainWindow>>>> = Rc::default();
        let out = Rc::clone(&slot);
        let shared = Arc::clone(&session);
        let handle = cx.open_window(scene.size(), move |window, cx| {
            let main = MainWindow::build(shared, None, window, cx);
            *out.borrow_mut() = Some(main.clone());
            // Comme dans `run` sur le Mac : seul le rectangle arrondi se peint.
            cx.new(|cx| gpui_component::Root::new(main, window, cx).bg(gpui::transparent_black()))
        })?;
        let handle: AnyWindowHandle = handle.into();
        let main = slot
            .borrow()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("la fenêtre principale"))?;
        settle(&mut cx, handle)?;
        for &key in scene.keys() {
            let stroke = Keystroke::parse(key)?;
            cx.update_window(handle, |_, window, cx| {
                window.dispatch_keystroke(stroke, cx);
            })?;
            settle(&mut cx, handle)?;
        }
        if let Scene::Recherche = scene {
            wait_for(&session, "les trois résultats", |s| {
                s.search.as_ref().is_some_and(|r| r.count == 3)
            })?;
        }

        // L'état final : rien ne glisse en pause, mais la vue suit le lecteur à
        // chaque tour de sa boucle.
        settle(&mut cx, handle)?;

        let image = cx.capture_screenshot(handle)?;
        image.save(path)?;
        drop(main);
        Ok(())
    }

    /// La fenêtre des réglages seule (ou sa feuille seule), sur la section
    /// de la scène, avec les doublures de l'app Mac.
    fn capture_settings(
        cx: &mut HeadlessAppContext,
        scene: Scene,
        session: Arc<Session>,
        path: &Path,
    ) -> anyhow::Result<()> {
        let page = cx.update(|cx| {
            cx.new(|cx| {
                let mut page = SettingsPage::new(Arc::clone(&session), None, cx);
                page.set_catalog_source(catalog);
                page.set_library_fixture(library());
                if let Scene::Reglages(section) = scene {
                    page.select(section, cx);
                }
                if let Scene::ReglagesDicteeRaccourci | Scene::ReglagesDicteeHyprland = scene {
                    // Linux et Windows, la dictée active sans lier sherpa :
                    // la prise directe d'une doublure, ou le portail d'un
                    // Hyprland factice.
                    page.set_system(System::Other);
                    page.set_dictation_live_fixture(true);
                    page.select(Section::Dictee, cx);
                    let (grabber, portal) = if let Scene::ReglagesDicteeHyprland = scene {
                        let portal = FakePortal::with_trigger(None)
                            .lists_session_only()
                            .on_hyprland(HyprSyntax::Classic);
                        (None, portal)
                    } else {
                        let grabber = Arc::new(FakeGrabber::new()) as Arc<dyn Grabber>;
                        (Some(grabber), FakePortal::absent())
                    };
                    let requests = cx.new(|_| DictationRequests::new());
                    let service_session = Arc::clone(&session);
                    let service = cx.new(|cx| {
                        ShortcutService::new(
                            requests,
                            service_session,
                            grabber,
                            Arc::new(portal),
                            cx,
                        )
                    });
                    page.set_shortcut_service(service, cx);
                }
                page.set_sheet_only(matches!(scene, Scene::Feuille(_)));
                page.load(cx);
                page
            })
        });
        let shown = page.clone();
        let handle = cx.open_window(scene.size(), move |window, cx| {
            let sidebar = shown.read(cx).sidebar_focus().clone();
            sidebar.focus(window, cx);
            let view = cx.new(|cx| SettingsWindow::new(shown, cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        })?;
        let handle: AnyWindowHandle = handle.into();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            settle(cx, handle)?;
            if page.read_with(cx, |p, _| p.loaded()) {
                break;
            }
            anyhow::ensure!(
                Instant::now() < deadline,
                "la page des réglages ne se charge pas"
            );
        }
        if let Scene::Feuille(kind) = scene {
            cx.update_window(handle, |_, window, cx| {
                page.update(cx, |p, cx| p.open_sheet(kind, window, cx))
            })?;
        }
        settle(cx, handle)?;
        let image = cx.capture_screenshot(handle)?;
        image.save(path)?;
        Ok(())
    }

    /// La pilule seule, à la taille de sa fenêtre, son ouverture et
    /// l'écriture du texte finies.
    fn capture_pill(cx: &mut HeadlessAppContext, scene: Scene, path: &Path) -> anyhow::Result<()> {
        let (phase, transcript, stats) = scene.pill();
        let handle = cx.open_window(scene.size(), move |_, cx| {
            cx.new(|cx| {
                let mut view = PillView::new(cx);
                view.set(phase, transcript, stats, cx);
                view
            })
        })?;
        let handle: AnyWindowHandle = handle.into();
        settle(cx, handle)?;
        settle(cx, handle)?;
        let image = cx.capture_screenshot(handle)?;
        image.save(path)?;
        Ok(())
    }

    /// Quelques tours de la boucle (horloge simulée), puis un rendu.
    fn settle(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> anyhow::Result<()> {
        for _ in 0..8 {
            cx.advance_clock(Duration::from_millis(250));
            cx.run_until_parked();
            cx.update_window(handle, |_, window, cx| window.draw(cx).clear(cx))?;
        }
        Ok(())
    }

    /// Attend, sans dormir, que le fil du lecteur ait publié l'état voulu.
    fn wait_for(
        session: &Session,
        what: &str,
        ok: impl Fn(&Snapshot) -> bool,
    ) -> anyhow::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ok(&session.snapshot()) {
            anyhow::ensure!(Instant::now() < deadline, "{what} : jamais publié");
            std::thread::yield_now();
        }
        Ok(())
    }
}
