//! L'autorisation du micro que Windows donne à l'app : lue dans le registre,
//! jamais demandée. Ailleurs, rien à autoriser côté app : `Unknown`.

/// Ce que le système dit de l'accès de l'utilisateur courant au micro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    Allowed,
    Denied,
    Unknown,
}

/// La clé du registre (sous `HKEY_CURRENT_USER`) et sa valeur.
#[cfg(windows)]
const KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
#[cfg(windows)]
const VALUE: &str = "Value";

/// La valeur lue (`Allow`, `Deny`) en autorisation ; une valeur absente ou
/// inconnue n'est ni un oui ni un non.
pub fn consent_from(value: Option<&str>) -> Consent {
    match value {
        Some("Allow") => Consent::Allowed,
        Some("Deny") => Consent::Denied,
        _ => Consent::Unknown,
    }
}

/// L'autorisation du micro. Peut toucher le registre : hors du fil de
/// l'interface.
#[cfg(windows)]
pub fn mic_consent() -> Consent {
    use crate::autostart::registry::Hkcu;
    use crate::autostart::run_key::UserKeys;
    let value = Hkcu.string(KEY, VALUE).ok().flatten();
    consent_from(value.as_deref())
}

/// L'autorisation du micro : hors Windows, l'app n'a rien à demander.
#[cfg(not(windows))]
pub fn mic_consent() -> Consent {
    Consent::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_value_maps_to_a_consent() {
        assert_eq!(consent_from(Some("Allow")), Consent::Allowed);
        assert_eq!(consent_from(Some("Deny")), Consent::Denied);
        assert_eq!(consent_from(Some("Prompt")), Consent::Unknown);
        assert_eq!(consent_from(Some("")), Consent::Unknown);
        assert_eq!(consent_from(None), Consent::Unknown);
    }
}
