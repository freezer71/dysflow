//! La dictée de l'app de bureau : les demandes, puis le son du micro, puis le moteur.

pub mod audio;
pub mod engine;
pub mod flow;
pub mod mic;
pub mod pill;
pub mod requests;
pub use requests::{DictationRequest, DictationRequests};
