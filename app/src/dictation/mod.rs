//! La dictée de l'app de bureau : les demandes, le son du micro, le moteur,
//! la marche, la pilule et sa fenêtre, et le contrôleur qui les relie.

pub mod audio;
pub mod consent;
pub mod controller;
pub mod deliver;
pub mod engine;
#[cfg(feature = "essai-micro")]
pub mod essai_micro;
pub mod flow;
pub mod mic;
pub mod pill;
pub mod requests;
pub mod system;
pub mod wayland;
pub mod window;
pub mod windows_paste;
pub use requests::{DictationRequest, DictationRequests};
