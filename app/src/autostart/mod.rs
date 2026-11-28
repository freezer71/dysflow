//! Ouvrir Dysflow à la connexion : un trait, deux états de l'interface
//! (`LoginSupport`), et le système qui s'en charge (`for_this_system`).

use std::sync::Arc;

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
    Ready(Arc<dyn LoginItem>),
}

impl std::fmt::Debug for LoginSupport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "Unavailable",
            Self::NoTray => "NoTray",
            Self::Ready(_) => "Ready",
        })
    }
}

/// Sans mécanisme : `Unavailable` ; avec, `Ready` si l'app reste en fond
/// (`resident`), `NoTray` sinon.
pub fn login_support(item: Option<&Arc<dyn LoginItem>>, resident: bool) -> LoginSupport {
    match item {
        None => LoginSupport::Unavailable,
        Some(item) if resident => LoginSupport::Ready(Arc::clone(item)),
        Some(_) => LoginSupport::NoTray,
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
    fn support_follows_item_and_residence() {
        let item: Arc<dyn LoginItem> = Arc::new(Fake);
        assert!(matches!(
            login_support(None, true),
            LoginSupport::Unavailable
        ));
        assert!(matches!(
            login_support(None, false),
            LoginSupport::Unavailable
        ));
        assert!(matches!(
            login_support(Some(&item), true),
            LoginSupport::Ready(_)
        ));
        assert!(matches!(
            login_support(Some(&item), false),
            LoginSupport::NoTray
        ));
        assert_eq!(format!("{:?}", login_support(Some(&item), true)), "Ready");
    }
}
