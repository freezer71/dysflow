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
    use dysflow::reader::view::Snapshot;
    use dysflow_app::desktop::{self, Prefs};
    use dysflow_app::session::Session;
    use dysflow_app::window::{MainWindow, Panel};
    use gpui::{
        px, size, AnyWindowHandle, AppContext, Entity, HeadlessAppContext, Pixels, Size, Styled,
    };

    /// Le dossier de sortie, donné par le script.
    const OUTPUT: &str = "DYSFLOW_CAPTURES_DIR";
    /// La taille du lecteur à l'ouverture (`frame::initial_bounds`, au plus
    /// 760 × 560), la même que côté Mac.
    const READER: (f32, f32) = (760.0, 560.0);
    /// La fenêtre des réglages du Mac (`ReglagesView.idealWidth/idealHeight`) :
    /// ici, le lecteur à cette taille, la page des réglages ouverte à côté.
    const SETTINGS: (f32, f32) = (880.0, 640.0);
    /// Le 12e mot du texte (indice global 11) : la pause de `lecture-en-cours`.
    const PAUSED_WORD: usize = 11;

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
        /// La seule page de réglages de GPUI (voix, vitesse, thème, police,
        /// langue), en face de la section Voix du Mac.
        ReglagesVoix,
    }

    impl Scene {
        const ALL: [Scene; 4] = [
            Scene::Repos,
            Scene::EnCours,
            Scene::Vide,
            Scene::ReglagesVoix,
        ];

        fn name(self) -> &'static str {
            match self {
                Scene::Repos => "lecture-repos",
                Scene::EnCours => "lecture-en-cours",
                Scene::Vide => "vide",
                Scene::ReglagesVoix => "reglages-voix",
            }
        }

        fn size(self) -> Size<Pixels> {
            let (w, h) = match self {
                Scene::ReglagesVoix => SETTINGS,
                _ => READER,
            };
            size(px(w), px(h))
        }

        fn has_text(self) -> bool {
            !matches!(self, Scene::Vide)
        }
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
        for scene in Scene::ALL {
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

        if let Scene::ReglagesVoix = scene {
            cx.update_window(handle, |_, window, cx| {
                main.update(cx, |m, cx| m.open_settings(window, cx))
            })?;
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                settle(&mut cx, handle)?;
                let page = main.read_with(&cx, |m, _| m.settings().clone());
                let open = main.read_with(&cx, |m, _| m.panel()) == Some(Panel::Settings);
                if open && page.read_with(&cx, |p, _| p.loaded()) {
                    break;
                }
                anyhow::ensure!(
                    Instant::now() < deadline,
                    "la page des réglages ne se charge pas"
                );
            }
        }
        // L'état final : rien ne glisse en pause, mais la vue suit le lecteur à
        // chaque tour de sa boucle.
        settle(&mut cx, handle)?;

        let image = cx.capture_screenshot(handle)?;
        image.save(path)?;
        drop(main);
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
