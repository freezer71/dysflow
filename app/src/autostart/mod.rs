//! Ouvrir Dysflow à la connexion : un trait, les états de l'interface
//! (`LoginSupport`), et le système qui s'en charge (`for_this_system`).

use std::sync::Arc;

use crate::tray::TrayStatus;

#[cfg(windows)]
pub mod registry;
pub mod run_key;
pub mod xdg;

/// Le lancement à la connexion de l'utilisateur, tel que le système le tient.
pub trait LoginItem: Send + Sync {
    /// Dysflow s'ouvrira-t-il à la prochaine connexion ?
    fn is_on(&self) -> Result<bool, String>;
    /// Le demande (`true`) ou le retire (`false`).
    fn set(&self, on: bool) -> Result<(), String>;
}

/// Ce que les réglages peuvent proposer.
#[derive(Clone)]
pub enum LoginSupport {
    /// Aucun mécanisme sur ce système.
    Unavailable,
    /// Un mécanisme existe, mais l'app ne reste pas en fond (pas d'icône) :
    /// ouvrir à la connexion n'aurait pas de sens.
    NoTray,
    /// Un mécanisme existe, l'hôte de l'icône démarre : on ne sait pas
    /// encore si l'app restera en fond (interrupteur grisé, sans raison).
    Pending,
    Ready(Arc<dyn LoginItem>),
}

impl std::fmt::Debug for LoginSupport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "Unavailable",
            Self::NoTray => "NoTray",
            Self::Pending => "Pending",
            Self::Ready(_) => "Ready",
        })
    }
}

/// Sans mécanisme : `Unavailable`. Avec, selon l'icône : affichée, `Ready`
/// (l'app reste en fond) ; son hôte démarre, `Pending` ; absente ou sans
/// hôte, `NoTray`.
pub fn login_support(item: Option<&Arc<dyn LoginItem>>, tray: TrayStatus) -> LoginSupport {
    let Some(item) = item else {
        return LoginSupport::Unavailable;
    };
    match tray {
        TrayStatus::Shown => LoginSupport::Ready(Arc::clone(item)),
        TrayStatus::Starting => LoginSupport::Pending,
        TrayStatus::Gone | TrayStatus::Unsupported => LoginSupport::NoTray,
    }
}

/// Le mécanisme de ce système. Seule l'app réelle l'appelle, jamais un essai :
/// il vise les vrais dossiers de l'utilisateur.
pub fn for_this_system() -> Option<Arc<dyn LoginItem>> {
    #[cfg(target_os = "linux")]
    {
        xdg::XdgAutostart::for_user().map(|item| Arc::new(item) as Arc<dyn LoginItem>)
    }
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().ok()?;
        Some(Arc::new(run_key::RunKey::new(registry::Hkcu, exe)) as Arc<dyn LoginItem>)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl LoginItem for Fake {
        fn is_on(&self) -> Result<bool, String> {
            Ok(false)
        }
        fn set(&self, _: bool) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn support_follows_item_and_icon() {
        let item: Arc<dyn LoginItem> = Arc::new(Fake);
        for tray in [
            TrayStatus::Starting,
            TrayStatus::Shown,
            TrayStatus::Gone,
            TrayStatus::Unsupported,
        ] {
            assert!(
                matches!(login_support(None, tray), LoginSupport::Unavailable),
                "{tray:?}"
            );
        }
        assert!(matches!(
            login_support(Some(&item), TrayStatus::Shown),
            LoginSupport::Ready(_)
        ));
        assert!(matches!(
            login_support(Some(&item), TrayStatus::Starting),
            LoginSupport::Pending
        ));
        for tray in [TrayStatus::Gone, TrayStatus::Unsupported] {
            assert!(
                matches!(login_support(Some(&item), tray), LoginSupport::NoTray),
                "{tray:?}"
            );
        }
        assert_eq!(
            format!("{:?}", login_support(Some(&item), TrayStatus::Shown)),
            "Ready"
        );
        assert_eq!(
            format!("{:?}", login_support(Some(&item), TrayStatus::Starting)),
            "Pending"
        );
    }
}
