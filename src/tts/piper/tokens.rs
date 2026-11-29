//! Le `tokens.txt` d'une voix Piper : les symboles que son modèle connaît.
//! sherpa-onnx traduit lui-même les points de code en identifiants (et pose
//! le début, la fin et les blancs entre phonèmes) : notre travail est de lui
//! donner les points de code que le fichier connaît, dans l'ordre.

use anyhow::{anyhow, bail, Result};
use std::collections::HashSet;

/// Les symboles connus d'une voix.
#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
#[derive(Debug)]
pub struct Tokens {
    known: HashSet<char>,
}

#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
impl Tokens {
    /// Lit un `tokens.txt` : une ligne `symbole id`. Le symbole peut être une
    /// espace : on coupe sur la dernière espace de la ligne.
    pub fn parse(text: &str) -> Result<Tokens> {
        let mut known = HashSet::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() {
                continue;
            }
            let number = index + 1;
            let (symbol, id) = line.rsplit_once(' ').ok_or_else(|| {
                anyhow!(crate::tr!(
                    en = "tokens.txt line {}: expected \"symbol id\"",
                    fr = "tokens.txt ligne {} : « symbole id » attendu",
                    number
                ))
            })?;
            if id.parse::<i32>().is_err() {
                bail!(crate::tr!(
                    en = "tokens.txt line {}: bad id",
                    fr = "tokens.txt ligne {} : identifiant incorrect",
                    number
                ));
            }
            let mut chars = symbol.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => {
                    known.insert(c);
                }
                _ => bail!(crate::tr!(
                    en = "tokens.txt line {}: one symbol expected",
                    fr = "tokens.txt ligne {} : un seul symbole attendu",
                    number
                )),
            }
        }
        Ok(Tokens { known })
    }

    /// Les points de code à donner à sherpa-onnx pour ce texte d'espeak-ng.
    /// Les liens U+0361 sont retirés (`dysflow-espeak` les met, piper-phonemize
    /// non), les drapeaux de langue aussi (comme piper-phonemize par défaut) ;
    /// on garde chaque caractère que `tokens.txt` connaît, dans l'ordre.
    pub fn codepoints(&self, ipa: &str) -> Vec<i32> {
        let untied = ipa.replace('\u{361}', "");
        crate::tts::kokoro::phonemes::without_language_flags(&untied)
            .chars()
            .filter(|c| self.known.contains(c))
            .map(|c| c as i32)
            .collect()
    }
}

/// Les phrases à donner à sherpa-onnx : `None` s'il n'y a rien à dire (pas
/// d'appel au moteur : le silence), sinon une seule phrase.
#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
pub fn sentences(codepoints: Vec<i32>) -> Option<Vec<Vec<i32>>> {
    if codepoints.is_empty() {
        None
    } else {
        Some(vec![codepoints])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKENS: &str = "_ 0\n^ 1\n$ 2\n  3\na 14\nt 15\nʃ 16\n";

    #[test]
    fn a_space_symbol_is_read() {
        let tokens = Tokens::parse(TOKENS).unwrap();
        assert_eq!(tokens.codepoints("a a"), [0x61, 0x20, 0x61]);
    }

    #[test]
    fn ties_and_language_flags_are_removed() {
        let tokens = Tokens::parse(TOKENS).unwrap();
        assert_eq!(tokens.codepoints("t\u{361}ʃ(en)a"), [0x74, 0x283, 0x61]);
    }

    #[test]
    fn unknown_symbols_are_dropped() {
        let tokens = Tokens::parse(TOKENS).unwrap();
        assert_eq!(tokens.codepoints("a😀中b"), [0x61]);
        assert_eq!(tokens.codepoints("😀"), Vec::<i32>::new());
    }

    #[test]
    fn a_malformed_line_is_named() {
        let error = Tokens::parse("a\n").unwrap_err().to_string();
        assert!(error.contains('1'), "{error}");
        let error = Tokens::parse("a 1\nb x\n").unwrap_err().to_string();
        assert!(error.contains('2'), "{error}");
    }

    #[test]
    fn nothing_to_say_gives_silence_without_sherpa() {
        assert_eq!(sentences(vec![]), None);
        assert_eq!(sentences(vec![97]), Some(vec![vec![97]]));
    }

    /// Les vrais `tokens.txt` des trois voix, dans `DYSFLOW_MODELS/<id>/`.
    #[test]
    #[ignore = "demande les vrais tokens.txt (DYSFLOW_MODELS)"]
    fn the_real_tokens_of_each_voice_parse() {
        let root = std::env::var_os("DYSFLOW_MODELS").expect("DYSFLOW_MODELS");
        for (id, _) in crate::tts::piper::ESPEAK_VOICES {
            let path = std::path::Path::new(&root).join(id).join("tokens.txt");
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let tokens = Tokens::parse(&text).unwrap_or_else(|e| panic!("{id}: {e}"));
            // Le trait d'espace et un phonème courant y sont.
            assert_eq!(tokens.codepoints(" a"), [0x20, 0x61], "{id}");
        }
    }
}
