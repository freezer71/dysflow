//! Voix Piper (VITS) : les phonèmes viennent de `dysflow-espeak`, jamais de
//! la crate `piper-phonemize` (GPL-3.0-or-later). Le moteur viendra à la
//! Task 5 ; ici, la partie pure.

pub mod tokens;

/// La voix espeak-ng de chaque paquet : le champ `espeak.voice` du
/// `<voix>.onnx.json` de son dépôt, à la révision épinglée du catalogue.
/// Les deux valeurs existent dans l'`espeak-ng-data/lang` que
/// `scripts/build-espeak.sh` copie : `roa/fr` (langue `fr`) et
/// `gmw/en-GB-x-rp` (langue `en-gb-x-rp`).
#[cfg_attr(not(feature = "stt-sherpa"), allow(dead_code))]
pub const ESPEAK_VOICES: [(&str, &str); 3] = [
    ("piper_fr_siwis_medium", "fr"),
    ("piper_fr_gilles_low", "fr"),
    ("piper_en_gb_alba_medium", "en-gb-x-rp"),
];
