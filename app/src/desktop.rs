//! Les réglages d'accessibilité du système : « Augmenter le contraste » et
//! « Réduire les animations », lus sur chaque système, plus la police du
//! bureau sous Linux.
//!
//! - macOS : `NSWorkspace` (`accessibilityDisplayShouldIncreaseContrast`,
//!   `accessibilityDisplayShouldReduceMotion`), relu à l'activation de la
//!   fenêtre et au changement d'apparence (`refresh`). Le réglage se change
//!   dans Réglages Système : la fenêtre perd l'activation, puis la relecture
//!   se fait au retour. Aucun observateur `NSNotificationCenter`.
//! - Windows : `SystemParametersInfoW` (`SPI_GETHIGHCONTRAST`,
//!   `SPI_GETCLIENTAREAANIMATION`), relu de la même façon.
//! - Linux : le portail des réglages (`org.freedesktop.appearance`), avec
//!   repli sur les clés de GNOME, par D-Bus. La lecture est asynchrone : une
//!   veille lit puis suit les changements, garde la dernière valeur (ce que
//!   rend `Source`), et elle seule appelle `apply`. Sans bus de session ni
//!   portail : les valeurs par défaut, une ligne sur la sortie d'erreur.
//!
//! Chaque lecture passe par `with_overrides` : `DYSFLOW_INCREASE_CONTRAST` et
//! `DYSFLOW_REDUCE_MOTION` (`1`/`true`, `0`/`false`) forcent la valeur, ce
//! qui montre le thème contrasté sur les trois systèmes.
//!
//! Les essais ne posent jamais `Source` (`install_platform` n'est appelé que
//! par `run`) : `refresh` n'y fait rien, aucun réglage réel n'est lu.

use std::sync::Arc;

use gpui::{App, Global, SharedString};

/// Ce que le système demande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Prefs {
    pub increase_contrast: bool,
    pub reduce_motion: bool,
}

impl Global for Prefs {}

/// La lecture des réglages du système, posée par `install_platform` seulement.
pub struct Source(pub Arc<dyn Fn() -> Prefs + Send + Sync>);

impl Global for Source {}

/// `HCF_HIGHCONTRASTON`, le drapeau de `HIGHCONTRASTW.dwFlags`.
const HCF_HIGHCONTRASTON: u32 = 1;

/// Les réglages de Windows : les drapeaux de `SPI_GETHIGHCONTRAST` et la
/// valeur de `SPI_GETCLIENTAREAANIMATION`. `None` : l'appel a échoué.
pub fn from_windows(
    high_contrast_flags: Option<u32>,
    client_area_animation: Option<bool>,
) -> Prefs {
    Prefs {
        increase_contrast: high_contrast_flags.is_some_and(|f| f & HCF_HIGHCONTRASTON != 0),
        reduce_motion: client_area_animation == Some(false),
    }
}

/// Les réglages de Linux. Le portail (`org.freedesktop.appearance`) ne
/// tranche que s'il dit 1 (`contrast`, `reduced-motion`) ; s'il dit 0 ou
/// rien, GNOME décide (`org.gnome.desktop.a11y.interface high-contrast`,
/// `org.gnome.desktop.interface enable-animations`).
pub fn from_portal(
    contrast: Option<u32>,
    reduced_motion: Option<u32>,
    gnome_high_contrast: Option<bool>,
    gnome_animations: Option<bool>,
) -> Prefs {
    Prefs {
        increase_contrast: contrast == Some(1) || gnome_high_contrast == Some(true),
        reduce_motion: reduced_motion == Some(1) || gnome_animations == Some(false),
    }
}

/// Les valeurs forcées par l'environnement : `"1"` et `"true"` forcent vrai,
/// `"0"` et `"false"` forcent faux, toute autre valeur ne change rien.
pub fn with_overrides(base: Prefs, contrast: Option<&str>, motion: Option<&str>) -> Prefs {
    fn forced(value: Option<&str>) -> Option<bool> {
        match value? {
            "1" | "true" => Some(true),
            "0" | "false" => Some(false),
            _ => None,
        }
    }
    Prefs {
        increase_contrast: forced(contrast).unwrap_or(base.increase_contrast),
        reduce_motion: forced(motion).unwrap_or(base.reduce_motion),
    }
}

/// `with_overrides`, avec `DYSFLOW_INCREASE_CONTRAST` et
/// `DYSFLOW_REDUCE_MOTION`.
fn with_env_overrides(base: Prefs) -> Prefs {
    let contrast = std::env::var("DYSFLOW_INCREASE_CONTRAST").ok();
    let motion = std::env::var("DYSFLOW_REDUCE_MOTION").ok();
    with_overrides(base, contrast.as_deref(), motion.as_deref())
}

/// Les familles essayées quand la police du bureau n'est pas installée.
const LINUX_UI_FONTS: [&str; 6] = [
    "Cantarell",
    "Adwaita Sans",
    "Noto Sans",
    "Ubuntu",
    "DejaVu Sans",
    "Liberation Sans",
];

/// La police de l'interface sous Linux. `desktop` est `font-name` de GNOME
/// (`"Cantarell 11"`) : sans sa taille finale, la famille si elle est
/// installée ; sinon la première installée de `LINUX_UI_FONTS` ; sinon
/// `None`, et l'interface garde `.SystemUIFont`.
pub fn pick_ui_font(desktop: Option<&str>, installed: &[SharedString]) -> Option<SharedString> {
    let is_installed = |family: &str| installed.iter().any(|f| f.as_ref() == family);
    let from_desktop = desktop.map(|name| {
        let name = name.trim();
        match name.rsplit_once(' ') {
            Some((family, size)) if size.parse::<f32>().is_ok() => family.trim(),
            _ => name,
        }
    });
    from_desktop
        .filter(|family| !family.is_empty() && is_installed(family))
        .or_else(|| LINUX_UI_FONTS.into_iter().find(|f| is_installed(f)))
        .map(|family| SharedString::from(family.to_string()))
}

/// Pose la lecture du système, applique une première lecture ; sous Linux,
/// lance la veille. Appelée par `run` seulement, jamais par les essais.
pub fn install_platform(cx: &mut App) {
    cx.set_global(platform::source());
    refresh(cx);
    platform::watch(cx);
}

/// Relit les réglages par `Source`. Sans `Source` (les essais), rien.
pub fn refresh(cx: &mut App) {
    let Some(source) = cx.try_global::<Source>() else {
        return;
    };
    let prefs = (source.0)();
    apply(prefs, cx);
}

/// Applique des réglages : le global, le thème contrasté, les animations
/// réduites (`App::reduce_motion`, lu par gpui-component). Rien ne se
/// redessine quand rien ne change (`set_increase_contrast`,
/// `set_reduce_motion`).
pub fn apply(prefs: Prefs, cx: &mut App) {
    cx.set_global(prefs);
    crate::theme::set_increase_contrast(prefs.increase_contrast, cx);
    cx.set_reduce_motion(prefs.reduce_motion);
}

/// Les réglages en place ; sans lecture, ceux par défaut.
pub fn current(cx: &App) -> Prefs {
    cx.try_global::<Prefs>().copied().unwrap_or_default()
}

#[cfg(target_os = "macos")]
mod platform {
    use std::sync::Arc;

    use gpui::App;
    use objc2_app_kit::NSWorkspace;

    use super::{with_env_overrides, Prefs, Source};

    /// `NSWorkspace`, lu sur le fil principal (`refresh` y tourne).
    pub(super) fn source() -> Source {
        Source(Arc::new(|| {
            let workspace = NSWorkspace::sharedWorkspace();
            with_env_overrides(Prefs {
                increase_contrast: workspace.accessibilityDisplayShouldIncreaseContrast(),
                reduce_motion: workspace.accessibilityDisplayShouldReduceMotion(),
            })
        }))
    }

    /// Pas de veille : la fenêtre relit à son activation.
    pub(super) fn watch(_cx: &mut App) {}
}

#[cfg(windows)]
mod platform {
    use std::sync::Arc;

    use gpui::App;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::UI::Accessibility::HIGHCONTRASTW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    };

    use super::{from_windows, with_env_overrides, Source};

    pub(super) fn source() -> Source {
        Source(Arc::new(|| {
            with_env_overrides(from_windows(high_contrast_flags(), client_area_animation()))
        }))
    }

    fn high_contrast_flags() -> Option<u32> {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        // SAFETY : `hc` est un `HIGHCONTRASTW` valide, `cbSize` rempli, et
        // sa taille est celle passée.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                std::mem::size_of::<HIGHCONTRASTW>() as u32,
                (&mut hc as *mut HIGHCONTRASTW).cast(),
                0,
            )
        };
        (ok != 0).then_some(hc.dwFlags)
    }

    fn client_area_animation() -> Option<bool> {
        let mut on: BOOL = 0;
        // SAFETY : `SPI_GETCLIENTAREAANIMATION` écrit un `BOOL` dans `on`.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut on as *mut BOOL).cast(),
                0,
            )
        };
        (ok != 0).then_some(on != 0)
    }

    /// Pas de veille : la fenêtre relit à son activation.
    pub(super) fn watch(_cx: &mut App) {}
}

#[cfg(target_os = "linux")]
mod platform {
    use std::sync::{Arc, Mutex, OnceLock};

    use ashpd::desktop::settings::{Contrast, ReducedMotion, Settings};
    use futures_lite::StreamExt;
    use gpui::{App, AppContext, SharedString};

    use super::{apply, from_portal, pick_ui_font, with_env_overrides, Prefs, Source};

    /// La dernière valeur connue, remplie par la veille ; `Source` la rend
    /// sans attendre D-Bus.
    fn latest() -> &'static Mutex<Prefs> {
        static LATEST: OnceLock<Mutex<Prefs>> = OnceLock::new();
        LATEST.get_or_init(|| Mutex::new(with_env_overrides(Prefs::default())))
    }

    fn store(prefs: Prefs) {
        *latest().lock().unwrap_or_else(|e| e.into_inner()) = prefs;
    }

    pub(super) fn source() -> Source {
        Source(Arc::new(|| {
            *latest().lock().unwrap_or_else(|e| e.into_inner())
        }))
    }

    /// Les valeurs brutes lues : le portail, puis GNOME.
    #[derive(Debug, Clone, Copy, Default)]
    struct Raw {
        contrast: Option<u32>,
        reduced_motion: Option<u32>,
        gnome_high_contrast: Option<bool>,
        gnome_animations: Option<bool>,
    }

    impl Raw {
        fn prefs(self) -> Prefs {
            with_env_overrides(from_portal(
                self.contrast,
                self.reduced_motion,
                self.gnome_high_contrast,
                self.gnome_animations,
            ))
        }
    }

    enum Change {
        Contrast(Contrast),
        Motion(ReducedMotion),
    }

    fn contrast_code(c: Contrast) -> u32 {
        match c {
            Contrast::High => 1,
            Contrast::NoPreference => 0,
        }
    }

    fn motion_code(m: ReducedMotion) -> u32 {
        match m {
            ReducedMotion::ReducedMotion => 1,
            ReducedMotion::NoPreference => 0,
        }
    }

    /// La connexion au portail et la première lecture, sur l'exécuteur
    /// d'arrière-plan. Rend aussi `font-name` de GNOME.
    async fn connect() -> ashpd::Result<(Settings, Raw, Option<String>)> {
        let settings = Settings::new().await?;
        let raw = Raw {
            contrast: settings.contrast().await.ok().map(contrast_code),
            reduced_motion: settings.reduced_motion().await.ok().map(motion_code),
            gnome_high_contrast: settings
                .read::<bool>("org.gnome.desktop.a11y.interface", "high-contrast")
                .await
                .ok(),
            gnome_animations: settings
                .read::<bool>("org.gnome.desktop.interface", "enable-animations")
                .await
                .ok(),
        };
        let font_name = settings
            .read::<String>("org.gnome.desktop.interface", "font-name")
            .await
            .ok();
        Ok((settings, raw, font_name))
    }

    /// La veille : la première lecture, la police du bureau, puis chaque
    /// changement, rendu au fil de GPUI par `apply`. Sans bus ni portail :
    /// les valeurs par défaut (déjà appliquées par `install_platform`), une
    /// ligne sur la sortie d'erreur, aucune panique.
    pub(super) fn watch(cx: &mut App) {
        cx.spawn(async move |cx| {
            let (settings, mut raw, font_name) = match cx.background_spawn(connect()).await {
                Ok(found) => found,
                Err(err) => {
                    eprintln!(
                        "dysflow: portail des réglages injoignable ({err}) : réglages par défaut"
                    );
                    return;
                }
            };
            let prefs = raw.prefs();
            store(prefs);
            cx.update(|cx| {
                apply(prefs, cx);
                let installed: Vec<SharedString> = cx
                    .text_system()
                    .all_font_names()
                    .into_iter()
                    .map(SharedString::from)
                    .collect();
                if let Some(family) = pick_ui_font(font_name.as_deref(), &installed) {
                    crate::theme::set_ui_font(family, cx);
                }
            });
            // Les flux empruntent `settings` : ils vivent dans cette tâche.
            // L'attente des signaux D-Bus ne bloque pas le fil de GPUI.
            let subscribed = async {
                let contrast = settings.receive_contrast_changed().await?;
                let motion = settings.receive_reduced_motion_changed().await?;
                ashpd::Result::Ok((contrast, motion))
            };
            let (contrast, motion) = match subscribed.await {
                Ok(streams) => streams,
                Err(err) => {
                    eprintln!("dysflow: changements du portail non suivis ({err})");
                    return;
                }
            };
            let changes = contrast
                .map(Change::Contrast)
                .or(motion.map(Change::Motion));
            futures_lite::pin!(changes);
            while let Some(change) = changes.next().await {
                match change {
                    Change::Contrast(c) => raw.contrast = Some(contrast_code(c)),
                    Change::Motion(m) => raw.reduced_motion = Some(motion_code(m)),
                }
                let prefs = raw.prefs();
                store(prefs);
                cx.update(|cx| apply(prefs, cx));
            }
        })
        .detach();
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod platform {
    use std::sync::Arc;

    use gpui::App;

    use super::{with_env_overrides, Prefs, Source};

    pub(super) fn source() -> Source {
        Source(Arc::new(|| with_env_overrides(Prefs::default())))
    }

    pub(super) fn watch(_cx: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_flags() {
        assert_eq!(
            from_windows(Some(1), Some(true)),
            Prefs {
                increase_contrast: true,
                reduce_motion: false
            }
        );
        assert_eq!(
            from_windows(Some(0b10), Some(false)),
            Prefs {
                increase_contrast: false,
                reduce_motion: true
            }
        );
        assert_eq!(from_windows(None, None), Prefs::default());
    }

    #[test]
    fn portal_first_then_gnome() {
        assert!(from_portal(Some(1), None, Some(false), None).increase_contrast);
        assert!(from_portal(None, None, Some(true), None).increase_contrast);
        assert!(from_portal(None, Some(1), None, Some(true)).reduce_motion);
        assert!(
            from_portal(Some(0), Some(0), None, Some(false)).reduce_motion,
            "le portail dit 0 : GNOME décide"
        );
    }

    #[test]
    fn portal_missing_means_defaults() {
        assert_eq!(from_portal(None, None, None, None), Prefs::default());
    }

    #[test]
    fn env_overrides_win() {
        let on = Prefs {
            increase_contrast: true,
            reduce_motion: true,
        };
        assert_eq!(
            with_overrides(Prefs::default(), Some("1"), Some("true")),
            on
        );
        assert_eq!(
            with_overrides(on, Some("0"), Some("false")),
            Prefs::default()
        );
        assert_eq!(with_overrides(on, Some("oui"), None), on);
    }

    #[test]
    fn ui_font_falls_back() {
        let installed: Vec<SharedString> = vec!["Noto Sans".into(), "Cantarell".into()];
        assert_eq!(
            pick_ui_font(Some("Cantarell 11"), &installed).as_deref(),
            Some("Cantarell")
        );
        assert_eq!(
            pick_ui_font(Some("Inter 10"), &installed).as_deref(),
            Some("Cantarell")
        );
        assert_eq!(pick_ui_font(None, &[]), None);
    }
}
