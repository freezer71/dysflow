//! Avec la dictée (feature `dictation`), sous Linux : le chemin où chercher
//! la bibliothèque C de sherpa-onnx, à côté du binaire.
//!
//! Le `build.rs` du cœur pose ce chemin pour ses propres cibles seulement
//! (`rustc-link-arg` ne vaut que pour le paquet qui l'émet) : sans cette
//! ligne, `dysflow-app` lié à libsherpa-onnx-c-api.so n'a aucun RUNPATH et ne
//! démarre pas (« cannot open shared object file », code 127). Le paquet
//! (scripts/package.sh) range la bibliothèque à côté de `dysflow-app` ; le
//! lien `$PREFIX/bin/dysflow-app` d'install.sh pointe vers ce dossier, et
//! `$ORIGIN` y désigne le vrai dossier du binaire, pas celui du lien.
//!
//! Rien sous Windows, où le dossier du binaire passe en premier ; rien sur
//! le Mac, où la dictée n'est jamais construite.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Le système de la cible, pas celui qui compile.
    let linux = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux");
    if linux && std::env::var_os("CARGO_FEATURE_DICTATION").is_some() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }
}
