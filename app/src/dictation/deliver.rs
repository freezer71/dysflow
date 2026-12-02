//! La remise du texte dicté à l'app qui a le clavier, là où GPUI ne peut
//! pas écrire le presse-papiers (Wayland, sans fenêtre de l'app au premier
//! plan) : le `Deliverer` colle le texte, ou au moins le copie.
//!
//! Comme `TextInserter.swift` du Mac, la saisie passe par le presse-papiers :
//! le texte y est écrit (transitoire), le raccourci de collage part, puis
//! l'ancien contenu revient. Le vrai moyen arrive avec Wayland ; les essais
//! passent par `FakeDeliverer`.

use std::sync::{Arc, Mutex};

use crate::hotkey::portal::BoxFuture;

/// Ce qu'est devenu le texte remis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Le texte est au presse-papiers et le collage est parti.
    Pasted,
    /// Le texte est au presse-papiers, sans collage possible : à l'utilisateur
    /// de faire Ctrl+V.
    Copied,
    /// Rien n'a pu s'écrire : la pilule garde le texte avec « Copier ».
    Unreachable,
}

/// Le moyen de saisie de ce bureau.
pub trait Deliverer: Send + Sync {
    /// Écrit le texte au presse-papiers (marqué transitoire) et envoie le
    /// raccourci de collage ; rend après l'envoi des touches, la remise de
    /// l'ancien contenu se fait ensuite, sans être attendue. L'appel
    /// lui-même ne bloque pas ; tout le travail est dans la future.
    fn paste(&self, text: String) -> BoxFuture<Delivery>;
    /// Une copie ordinaire, qui reste ; `false` si elle est impossible.
    /// L'appel lui-même ne bloque pas ; tout le travail est dans la future.
    fn copy(&self, text: String) -> BoxFuture<bool>;
}

/// La doublure des essais : elle note les textes reçus et rend les réponses
/// données. `hold` retient les collages et les copies jusqu'à `release`.
pub struct FakeDeliverer {
    paste: Delivery,
    copy: bool,
    pasted: Mutex<Vec<String>>,
    copied: Mutex<Vec<String>>,
    /// Ouvert par `hold` : un collage attend que l'émetteur soit lâché.
    gate: Mutex<Option<(async_channel::Sender<()>, async_channel::Receiver<()>)>>,
}

impl FakeDeliverer {
    pub fn new(paste: Delivery, copy: bool) -> Arc<Self> {
        Arc::new(FakeDeliverer {
            paste,
            copy,
            pasted: Mutex::new(Vec::new()),
            copied: Mutex::new(Vec::new()),
            gate: Mutex::new(None),
        })
    }

    /// Les textes collés, dans l'ordre.
    pub fn pasted(&self) -> Vec<String> {
        self.pasted.lock().unwrap().clone()
    }

    /// Les textes copiés, dans l'ordre.
    pub fn copied(&self) -> Vec<String> {
        self.copied.lock().unwrap().clone()
    }

    /// Les collages et les copies suivants ne rendent qu'après `release`.
    pub fn hold(&self) {
        *self.gate.lock().unwrap() = Some(async_channel::bounded(1));
    }

    /// Les collages et les copies retenus rendent leur réponse.
    pub fn release(&self) {
        self.gate.lock().unwrap().take();
    }
}

impl Deliverer for FakeDeliverer {
    fn paste(&self, text: String) -> BoxFuture<Delivery> {
        self.pasted.lock().unwrap().push(text);
        let gate = self.gate.lock().unwrap().as_ref().map(|(_, r)| r.clone());
        let outcome = self.paste;
        Box::pin(async move {
            if let Some(gate) = gate {
                // L'émetteur lâché par `release` ferme le canal.
                let _ = gate.recv().await;
            }
            outcome
        })
    }

    fn copy(&self, text: String) -> BoxFuture<bool> {
        self.copied.lock().unwrap().push(text);
        let gate = self.gate.lock().unwrap().as_ref().map(|(_, r)| r.clone());
        let copied = self.copy;
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            copied
        })
    }
}
