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
//! Rien sous Windows, où le dossier du binaire passe en premier ; rien sur
//! le Mac, où la dictée n'est jamais construite.
//!
//! Sous Windows (MSVC) : l'icône de l'exe. `assets/logo/dysflow.ico` devient
//! un fichier de ressources (`build/res.rs`) que l'éditeur de liens prend tel
//! quel ; sans lui, GPUI ne trouve pas sa ressource n° 1 et Windows montre
//! l'icône par défaut dans la barre des tâches. Les essais du paquet la
//! portent aussi (`tests/windows_icon.rs`).

#[path = "build/res.rs"]
mod res;

const ICO: &str = "../assets/logo/dysflow.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build/res.rs");
    // Le système de la cible, pas celui qui compile.
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "linux" && std::env::var_os("CARGO_FEATURE_DICTATION").is_some() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if os == "windows" && msvc {
        println!("cargo:rerun-if-changed={ICO}");
        let ico = std::fs::read(ICO).expect("assets/logo/dysflow.ico (scripts/logo.sh)");
        let res = res::ico_to_res(&ico).expect("l'icône de Windows se convertit");
        let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("dysflow.res");
        std::fs::write(&out, res).expect("le fichier de ressources s'écrit");
        println!("cargo:rustc-link-arg={}", out.display());
    }
}
