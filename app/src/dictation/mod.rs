//! La dictée de l'app de bureau : les demandes, puis le son du micro.

pub mod audio;
pub mod mic;
pub mod requests;
pub use requests::{DictationRequest, DictationRequests};
