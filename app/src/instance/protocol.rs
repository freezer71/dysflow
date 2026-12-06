//! Le protocole de l'instance unique : une ligne de texte par message, sans
//! aucun accès au système (le transport l'ajoute par-dessus).
//!
//! Les ordres (version 2) : `dysflow-app 2 afficher`,
//! `dysflow-app 2 ouvrir <chemin>`, `dysflow-app 2 dicter`,
//! `dysflow-app 2 dicter-annuler`, `dysflow-app 2 lire`,
//! `dysflow-app 2 lecteur`. Le chemin est absolu, pris en octets, chaque octet hors de `[A-Za-z0-9/._~-]` devenant
//! `%XX`. Les réponses : `ok`, `indisponible`, `erreur <texte>`, `version <n>`.

use std::path::{Path, PathBuf};

/// La version du protocole, écrite dans chaque ordre.
pub const VERSION: u32 = 2;

/// La longueur maximale d'une ligne (sans le saut de ligne), en octets.
pub const MAX_LINE: usize = 64 * 1024;

const PREFIX: &str = "dysflow-app";

/// Ce qu'un lancement demande à l'instance en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Ramener la fenêtre.
    Show,
    /// Ouvrir ce fichier (chemin absolu).
    Open(PathBuf),
    /// Démarrer la dictée.
    Dictate,
    /// Annuler la dictée en cours.
    CancelDictation,
    /// Lire la sélection à voix haute.
    ReadSelection,
    /// Montrer ou masquer le lecteur.
    ToggleReader,
}

/// La réponse de l'instance en cours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Ok,
    /// L'ordre est connu mais ne peut pas être exécuté ici.
    Unavailable,
    Error(String),
    /// L'instance parle une autre version du protocole.
    Version(u32),
}

/// L'ordre sur une ligne, sans `\n`. `Err` si le chemin ne se représente pas
/// (sous Windows, un chemin UTF-16 invalide) ou si la ligne dépasse `MAX_LINE`.
pub fn encode_order(order: &Order) -> Result<String, String> {
    let line = match order {
        Order::Show => format!("{PREFIX} {VERSION} afficher"),
        Order::Dictate => format!("{PREFIX} {VERSION} dicter"),
        Order::CancelDictation => format!("{PREFIX} {VERSION} dicter-annuler"),
        Order::ReadSelection => format!("{PREFIX} {VERSION} lire"),
        Order::ToggleReader => format!("{PREFIX} {VERSION} lecteur"),
        Order::Open(path) => {
            let bytes = path_bytes(path).ok_or_else(|| {
                dysflow::tr!(
                    en = "This path cannot be sent: {}",
                    fr = "Ce chemin ne peut pas être transmis : {}",
                    path.display()
                )
            })?;
            format!("{PREFIX} {VERSION} ouvrir {}", percent_encode(&bytes))
        }
    };
    if line.len() > MAX_LINE {
        return Err(dysflow::tr!("This path is too long", "Ce chemin est trop long").into());
    }
    Ok(line)
}

/// Lit une ligne d'ordre. `Err(Answer::Version(VERSION))` pour une autre
/// version, `Err(Answer::Error(_))` pour tout le reste.
pub fn decode_order(line: &str) -> Result<Order, Answer> {
    let line = strip_eol(line);
    if line.len() > MAX_LINE {
        return Err(refused(dysflow::tr!("Line too long", "Ligne trop longue")));
    }
    let unreadable = || refused(dysflow::tr!("Unreadable order", "Ordre illisible"));
    let rest = line
        .strip_prefix(PREFIX)
        .and_then(|r| r.strip_prefix(' '))
        .ok_or_else(unreadable)?;
    let (version, rest) = rest.split_once(' ').ok_or_else(unreadable)?;
    let version: u32 = version.parse().map_err(|_| unreadable())?;
    if version != VERSION {
        return Err(Answer::Version(VERSION));
    }
    match rest {
        "afficher" => Ok(Order::Show),
        "dicter" => Ok(Order::Dictate),
        "dicter-annuler" => Ok(Order::CancelDictation),
        "lire" => Ok(Order::ReadSelection),
        "lecteur" => Ok(Order::ToggleReader),
        _ => {
            let encoded = rest.strip_prefix("ouvrir ").ok_or_else(unreadable)?;
            let bytes = percent_decode(encoded).ok_or_else(unreadable)?;
            let path = path_from_bytes(bytes).ok_or_else(unreadable)?;
            if !path.is_absolute() {
                return Err(refused(dysflow::tr!(
                    "The path must be absolute",
                    "Le chemin doit être absolu"
                )));
            }
            Ok(Order::Open(path))
        }
    }
}

/// La réponse sur une ligne, sans `\n` (les retours à la ligne du texte
/// d'erreur deviennent des espaces).
pub fn encode_answer(answer: &Answer) -> String {
    match answer {
        Answer::Ok => "ok".to_owned(),
        Answer::Unavailable => "indisponible".to_owned(),
        Answer::Error(text) => format!("erreur {}", text.replace(['\r', '\n'], " ")),
        Answer::Version(n) => format!("version {n}"),
    }
}

/// Lit une ligne de réponse ; une ligne illisible donne `Answer::Error(_)`.
pub fn decode_answer(line: &str) -> Answer {
    let line = strip_eol(line);
    match line {
        "ok" => Answer::Ok,
        "indisponible" => Answer::Unavailable,
        "erreur" => Answer::Error(String::new()),
        _ => {
            if let Some(text) = line.strip_prefix("erreur ") {
                return Answer::Error(text.to_owned());
            }
            match line.strip_prefix("version ").map(str::parse) {
                Some(Ok(n)) => Answer::Version(n),
                _ => Answer::Error(dysflow::tr!("Unreadable answer", "Réponse illisible").into()),
            }
        }
    }
}

/// Décode la ligne, appelle `sink` seulement si l'ordre est valide, rend la
/// réponse encodée.
pub fn respond(line: &str, sink: impl FnOnce(Order) -> Answer) -> String {
    match decode_order(line) {
        Ok(order) => encode_answer(&sink(order)),
        Err(answer) => encode_answer(&answer),
    }
}

fn refused(text: impl Into<String>) -> Answer {
    Answer::Error(text.into())
}

fn strip_eol(line: &str) -> &str {
    line.strip_suffix('\n')
        .map_or(line, |l| l.strip_suffix('\r').unwrap_or(l))
}

#[cfg(unix)]
fn path_bytes(path: &Path) -> Option<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    Some(path.as_os_str().as_bytes().to_vec())
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Option<Vec<u8>> {
    path.to_str().map(|s| s.as_bytes().to_vec())
}

#[cfg(unix)]
fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() || b"/._~-".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let raw = text.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Un chemin absolu pour le système qui exécute le test.
    fn absolute(tail: &str) -> PathBuf {
        #[cfg(windows)]
        let root = r"C:\Users\a b";
        #[cfg(not(windows))]
        let root = "/home/a b";
        PathBuf::from(root).join(tail)
    }

    #[test]
    fn orders_have_their_exact_wire_form() {
        assert_eq!(
            encode_order(&Order::Show).unwrap(),
            format!("dysflow-app {VERSION} afficher")
        );
        assert_eq!(
            encode_order(&Order::Dictate).unwrap(),
            format!("dysflow-app {VERSION} dicter")
        );
        assert_eq!(
            encode_order(&Order::CancelDictation).unwrap(),
            format!("dysflow-app {VERSION} dicter-annuler")
        );
        assert_eq!(
            encode_order(&Order::ReadSelection).unwrap(),
            format!("dysflow-app {VERSION} lire")
        );
        assert_eq!(
            encode_order(&Order::ToggleReader).unwrap(),
            format!("dysflow-app {VERSION} lecteur")
        );
        let open = Order::Open(absolute("100%"));
        #[cfg(windows)]
        let wire = format!("dysflow-app {VERSION} ouvrir C%3A%5CUsers%5Ca%20b%5C100%25");
        #[cfg(not(windows))]
        let wire = format!("dysflow-app {VERSION} ouvrir /home/a%20b/100%25");
        assert_eq!(encode_order(&open).unwrap(), wire);
        assert_eq!(
            encode_order(&Order::Show).unwrap(),
            "dysflow-app 2 afficher"
        );
        let accent = Order::Open(absolute("é.pdf"));
        assert!(encode_order(&accent).unwrap().ends_with("%C3%A9.pdf"));
        for order in [
            Order::Show,
            Order::Dictate,
            Order::CancelDictation,
            Order::ReadSelection,
            Order::ToggleReader,
            open,
            accent,
        ] {
            assert_eq!(decode_order(&encode_order(&order).unwrap()), Ok(order));
        }
    }

    #[test]
    fn a_trailing_line_break_is_ignored() {
        assert_eq!(
            decode_order(&format!("dysflow-app {VERSION} afficher\r\n")),
            Ok(Order::Show)
        );
        assert_eq!(decode_answer("ok\r\n"), Answer::Ok);
    }

    #[cfg(unix)]
    #[test]
    fn paths_round_trip_byte_for_byte() {
        use std::os::unix::ffi::OsStrExt;
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/x\xff\n y%.txt"));
        let order = Order::Open(odd);
        assert_eq!(decode_order(&encode_order(&order).unwrap()), Ok(order));
    }

    #[cfg(windows)]
    #[test]
    fn a_path_that_is_not_unicode_is_not_encoded() {
        use std::os::windows::ffi::OsStringExt;
        let lone = std::ffi::OsString::from_wide(&[0x43, 0x3a, 0x5c, 0xd800]);
        assert!(encode_order(&Order::Open(PathBuf::from(lone))).is_err());
    }

    #[test]
    fn bad_lines_are_refused_without_reaching_the_sink() {
        let other = VERSION + 1;
        assert_eq!(
            decode_order(&format!("dysflow-app {other} afficher")),
            Err(Answer::Version(VERSION))
        );
        // Une instance d'avant les ordres de lecture parle la version 1.
        assert_eq!(
            decode_order("dysflow-app 1 afficher"),
            Err(Answer::Version(VERSION))
        );
        for line in [
            "bonjour",
            "dysflow-app {v} danser",
            "dysflow-app {v} ouvrir",
            "dysflow-app {v} ouvrir %ZZ",
            "dysflow-app {v} ouvrir notes.pdf",
            "dysflow-app {v} afficher en trop",
            "dysflow-app {v} lire en trop",
            "dysflow-app {v} lecteur en trop",
            "dysflow-app x afficher",
        ] {
            let line = line.replace("{v}", &VERSION.to_string());
            assert!(
                matches!(decode_order(&line), Err(Answer::Error(_))),
                "{line}"
            );
        }
        let long = format!("dysflow-app {VERSION} ouvrir /{}", "a".repeat(MAX_LINE));
        assert!(matches!(decode_order(&long), Err(Answer::Error(_))));
        let reply = respond(&format!("dysflow-app {other} afficher"), |_| {
            panic!("pas d'ordre")
        });
        assert_eq!(reply, format!("version {VERSION}"));
    }

    #[test]
    fn answers_have_their_exact_wire_form() {
        assert_eq!(encode_answer(&Answer::Ok), "ok");
        assert_eq!(encode_answer(&Answer::Unavailable), "indisponible");
        assert_eq!(encode_answer(&Answer::Error("a\nb".into())), "erreur a b");
        assert_eq!(encode_answer(&Answer::Version(1)), "version 1");
        for a in [
            Answer::Ok,
            Answer::Unavailable,
            Answer::Error("x y".into()),
            Answer::Version(3),
        ] {
            assert_eq!(decode_answer(&encode_answer(&a)), a);
        }
        assert!(matches!(decode_answer("n'importe quoi"), Answer::Error(_)));
        assert!(matches!(decode_answer("version x"), Answer::Error(_)));
        let reply = respond(&format!("dysflow-app {VERSION} dicter"), |o| {
            assert_eq!(o, Order::Dictate);
            Answer::Unavailable
        });
        assert_eq!(reply, "indisponible");
    }
}
