//! Les demandes de dictée : le point d'entrée que la dictée branchera. Les
//! ordres de l'instance unique et l'icône y demandent une dictée ; la
//! dictée, elle, y dit si elle est disponible, en cours, et sa dernière
//! transcription. Rien ici n'enregistre ni ne transcrit.

use gpui::{Context, EventEmitter};

/// Ce qu'on demande à la dictée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationRequest {
    /// Démarrer, ou arrêter celle en cours.
    Toggle,
    /// Annuler celle en cours.
    Cancel,
}

/// L'état de la dictée tel qu'elle le publie, et les demandes qu'elle reçoit
/// (`DictationRequest`, par `cx.subscribe`). Chaque changement d'état
/// prévient ses observateurs (`AppShell` refait le menu de l'icône).
#[derive(Debug, Default)]
pub struct DictationRequests {
    available: bool,
    active: bool,
    last_dictation: Option<String>,
}

impl EventEmitter<DictationRequest> for DictationRequests {}

impl DictationRequests {
    /// Rien de disponible, rien en cours, pas de dernière dictée.
    pub fn new() -> Self {
        Self::default()
    }

    /// Émet toujours `r` (la dictée décide) ; rend `available()`.
    pub fn request(&mut self, r: DictationRequest, cx: &mut Context<Self>) -> bool {
        cx.emit(r);
        self.available
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn set_available(&mut self, on: bool, cx: &mut Context<Self>) {
        self.available = on;
        cx.notify();
    }

    /// Une dictée en cours garde l'app, même sans fenêtre ni icône.
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_active(&mut self, on: bool, cx: &mut Context<Self>) {
        self.active = on;
        cx.notify();
    }

    pub fn last_dictation(&self) -> Option<&str> {
        self.last_dictation.as_deref()
    }

    pub fn set_last_dictation(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        self.last_dictation = text;
        cx.notify();
    }
}
