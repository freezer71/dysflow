//! Le presse-papiers de la saisie sous Wayland, hors de GPUI : sa propre
//! connexion au compositeur, le premier `wl_seat` annoncé, et
//! `ext-data-control-v1` (sinon `zwlr-data-control-unstable-v1`, version 1 ou 2),
//! qui lit et écrit la sélection sans que l'app ait le clavier.
//!
//! Un fil `dysflow-saisie` mène la connexion sous calloop : il ne se réveille
//! que par un événement Wayland, un ordre du `Clipboard` (canal calloop) ou la
//! minuterie d'une remise. Il sert les `send` de nos sources sans jamais
//! bloquer (un petit fil par envoi) et finit quand le `Clipboard` est lâché.
//!
//! Les méthodes publiques du `Clipboard` sont des appels **bloquants** (jusqu'à
//! une seconde), faits pour un fil de fond — le `Deliverer` les appelle dans sa
//! future, sur l'exécuteur de fond. Jamais sur le fil de l'interface.
//!
//! La tâche 4 ajoute le clavier virtuel sur la même connexion, le même siège et
//! la même boucle par `Clipboard::run` (une fermeture exécutée sur le fil, avec
//! l'état `LoopState`) et rend l'ancien contenu par `Clipboard::restore_after`,
//! dont la minuterie vit sur le fil, même si la future de l'appelant est lâchée.
//!
//! « Lire la sélection » lit par `Clipboard::read_text` la sélection primaire
//! (portée par `ext-data-control-v1` et par `zwlr-data-control` version 2) ou
//! le presse-papiers, sans focus non plus.

use super::rules::{
    should_restore, text_mime, wants_wayland, what_to_restore, ReadError, Restore, Saved,
    READ_DEADLINE, SAVE_DEADLINE, SAVE_LIMIT, SECRET_HINT, TEXT_MIMES,
};
use calloop::channel::{self, Channel};
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopHandle, LoopSignal};
use calloop_wayland_source::WaylandSource;
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::io::Errno;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wayland_client::backend::{ObjectId, WaylandError};
use wayland_client::globals::{registry_queue_init, GlobalList, GlobalListContents};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::{self, ExtDataControlManagerV1},
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::{self, ZwlrDataControlManagerV1},
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

/// L'attente maximale d'une réponse du fil (la lecture de l'ancien contenu
/// prend au plus `SAVE_DEADLINE`) : au-delà, l'appel rend son échec.
const REPLY_LIMIT: Duration = Duration::from_secs(1);
/// Le temps laissé à une app pour lire ce qu'une de nos sources lui envoie.
const SEND_LIMIT: Duration = Duration::from_secs(10);
/// La taille des lectures d'un tube.
const CHUNK: usize = 64 * 1024;

/// Le presse-papiers Wayland de la saisie. `Send + Sync` : il se garde dans
/// le `Deliverer` et s'appelle depuis n'importe quel fil de fond.
pub struct Clipboard {
    orders: channel::Sender<Order>,
    thread: Option<JoinHandle<()>>,
    /// Faux dès l'événement `finished` de l'appareil (partagé avec le fil).
    device_alive: Arc<AtomicBool>,
    /// Le protocole porte la sélection primaire.
    primary: bool,
}

/// Quelle sélection lire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// Le presse-papiers (Ctrl+C).
    Clipboard,
    /// La sélection primaire (le texte surligné, celui du clic du milieu).
    Primary,
}

/// La source écrite par `set_text` : dit si elle est toujours la sélection.
#[derive(Debug, Clone)]
pub struct Owned {
    alive: Arc<AtomicBool>,
    /// Vrai dès qu'une autre de nos sources l'a remplacée (`take_over`).
    replaced: Arc<AtomicBool>,
}

impl Owned {
    /// Faux dès que le compositeur l'a remplacée (événement `cancelled`) :
    /// quelqu'un a copié autre chose.
    pub fn still_ours(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Vrai si c'est notre source suivante qui l'a remplacée (la dictée
    /// suivante, une copie, une remise), pas une autre app.
    fn replaced_by_us(&self) -> bool {
        self.replaced.load(Ordering::SeqCst)
    }
}

/// Un ordre pour le fil.
enum Order {
    Save(mpsc::SyncSender<Restore>),
    /// La lecture finie, renvoyée par son fil pour être notée sur le fil.
    Saved(Restore, mpsc::SyncSender<Restore>),
    SetText {
        text: String,
        transient: bool,
        reply: mpsc::SyncSender<Result<Owned, String>>,
    },
    /// Les octets du type que `pick` choisit parmi ceux offerts par
    /// `selection`.
    Read {
        selection: Selection,
        pick: fn(&[String]) -> Option<&'static str>,
        reply: mpsc::SyncSender<Option<Vec<u8>>>,
    },
    Restore {
        restore: Restore,
        owned: Owned,
        after: Duration,
        done: Option<mpsc::SyncSender<()>>,
    },
    Run(Box<dyn FnOnce(&mut LoopState) + Send>),
    /// Rien : réveille la boucle, dont la `WaylandSource` envoie avant de se
    /// rendormir ce qu'un envoi partiel a laissé (`Waker`).
    Wake,
    Quit,
}

/// Réveille le fil `dysflow-saisie` depuis un autre fil, pour qu'il envoie
/// au compositeur ce qu'un `flush` partiel (`WouldBlock`) a laissé.
#[derive(Clone)]
pub struct Waker(channel::Sender<Order>);

impl Waker {
    pub fn wake(&self) {
        let _ = self.0.send(Order::Wake);
    }
}

/// La ligne sur stderr, une fois par lancement.
static WARNED: AtomicBool = AtomicBool::new(false);

impl Clipboard {
    /// `None` sans `WAYLAND_DISPLAY`, sans compositeur joignable, ou sans aucun
    /// des deux gestionnaires de data-control (la raison sur stderr, une fois).
    /// Bloquant (un aller-retour avec le compositeur) : jamais sur le fil de
    /// l'interface.
    pub fn connect() -> Option<Clipboard> {
        if !wants_wayland(std::env::var("WAYLAND_DISPLAY").ok().as_deref()) {
            return None;
        }
        match Clipboard::open() {
            Ok(clipboard) => Some(clipboard),
            Err(why) => {
                if !WARNED.swap(true, Ordering::SeqCst) {
                    eprintln!("dysflow: pas de presse-papiers Wayland pour la saisie ({why})");
                }
                None
            }
        }
    }

    /// Comme `connect`, sans rien écrire : la raison est rendue. Bloquant.
    pub fn open() -> Result<Clipboard, String> {
        if !wants_wayland(std::env::var("WAYLAND_DISPLAY").ok().as_deref()) {
            return Err("WAYLAND_DISPLAY absent".to_string());
        }
        Clipboard::try_connect()
    }

    fn try_connect() -> Result<Clipboard, String> {
        let device_alive = Arc::new(AtomicBool::new(true));
        let (orders, channel) = channel::channel();
        let (ready, is_ready) = mpsc::sync_channel(1);
        let back = orders.clone();
        let alive = device_alive.clone();
        // La connexion, le registre (un aller-retour) et tout le reste se font
        // sur le fil : un compositeur figé n'y retient que lui, et `connect`
        // rend au plus `REPLY_LIMIT` plus tard.
        let thread = std::thread::Builder::new()
            .name("dysflow-saisie".into())
            .spawn(move || match prepare(alive) {
                Ok(parts) => run(parts, channel, back, ready),
                Err(why) => {
                    let _ = ready.send(Err(why));
                }
            })
            .map_err(|e| format!("fil dysflow-saisie : {e}"))?;
        match is_ready.recv_timeout(REPLY_LIMIT) {
            Ok(Ok(primary)) => Ok(Clipboard {
                orders,
                thread: Some(thread),
                device_alive,
                primary,
            }),
            Ok(Err(why)) => {
                let _ = thread.join();
                Err(why)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = thread.join();
                Err("le fil dysflow-saisie s'est arrêté".to_string())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Le compositeur ne répond pas : le fil, lâché sans `join`, finit
                // à son premier ordre s'il se débloque un jour.
                let _ = orders.send(Order::Quit);
                Err("le compositeur ne répond pas".to_string())
            }
        }
    }

    fn ask<R>(&self, order: impl FnOnce(mpsc::SyncSender<R>) -> Order) -> Option<R> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.orders.send(order(reply)).ok()?;
        answer.recv_timeout(REPLY_LIMIT).ok()
    }

    /// Lit la sélection courante (chaque format offert, `SAVE_DEADLINE` et
    /// `SAVE_LIMIT` au total) et dit quoi remettre. Si la sélection courante
    /// est l'une de nos sources, rend ce qu'elle tient lieu de garder (voir
    /// `LoopState::stand_in`). `Leave` si le fil ne répond pas. Bloquant.
    pub fn save(&self) -> Restore {
        self.ask(Order::Save).unwrap_or(Restore::Leave)
    }

    /// Écrit `text` dans le presse-papiers : une source qui offre `TEXT_MIMES`
    /// (et `SECRET_HINT` si `transient`) devient la sélection. Bloquant.
    ///
    /// `transient: true` doit suivre le `save()` du même collage : la source
    /// prend ce `save` comme l'ancien contenu qu'elle remplace (sans `save`
    /// juste avant, elle tient lieu de `Leave` et rien ne sera remis).
    pub fn set_text(&self, text: &str, transient: bool) -> Result<Owned, String> {
        self.ask(|reply| Order::SetText {
            text: text.to_string(),
            transient,
            reply,
        })
        .unwrap_or_else(|| Err("le fil dysflow-saisie ne répond pas".to_string()))
    }

    /// Remet l'ancien contenu si `owned` est toujours la sélection : `Formats`
    /// → une nouvelle source qui sert les octets gardés ; `Nothing` → plus de
    /// sélection ; `Leave` → rien. Bloquant, jusqu'à ce que ce soit fait.
    pub fn restore(&self, restore: Restore, owned: &Owned) {
        let owned = owned.clone();
        let _ = self.ask(|done| Order::Restore {
            restore,
            owned,
            after: Duration::ZERO,
            done: Some(done),
        });
    }

    /// Comme `restore`, mais après `after`, par une minuterie du fil : rend
    /// aussitôt, et la remise se fait même si l'appelant n'attend plus.
    pub fn restore_after(&self, after: Duration, restore: Restore, owned: Owned) {
        let _ = self.orders.send(Order::Restore {
            restore,
            owned,
            after,
            done: None,
        });
    }

    /// Le texte de `selection` (le meilleur de `READ_MIMES` offert), lu en au
    /// plus `READ_DEADLINE` et `SAVE_LIMIT` octets : un propriétaire qui ne
    /// répond pas ne retient pas l'appelant. `None` : pas de sélection, pas
    /// de texte, lecture incomplète, ou pas de primaire ici. Bloquant.
    pub fn read_text(&self, selection: Selection) -> Option<String> {
        self.read(selection, text_mime)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    /// La valeur de `SECRET_HINT` offerte par le presse-papiers (un
    /// gestionnaire de mots de passe l'offre, valant `secret`) ; `None` si
    /// elle n'est pas offerte. Bloquant.
    pub fn secret_hint(&self) -> Option<Vec<u8>> {
        self.read(Selection::Clipboard, |offered| {
            offered
                .iter()
                .any(|mime| mime == SECRET_HINT.0)
                .then_some(SECRET_HINT.0)
        })
    }

    fn read(
        &self,
        selection: Selection,
        pick: fn(&[String]) -> Option<&'static str>,
    ) -> Option<Vec<u8>> {
        self.ask(|reply| Order::Read {
            selection,
            pick,
            reply,
        })
        .flatten()
    }

    /// Vrai si le compositeur porte la sélection primaire par data-control
    /// (`ext-data-control-v1`, `zwlr-data-control` version 2 et plus).
    pub fn has_primary(&self) -> bool {
        self.primary
    }

    /// Faux si le fil s'est arrêté (connexion perdue, compositeur parti) ou si
    /// l'appareil de data-control a fini (siège parti) : tout appel échoue
    /// alors, et il faut un nouveau `connect`.
    pub fn alive(&self) -> bool {
        self.device_alive.load(Ordering::SeqCst)
            && self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// De quoi réveiller le fil (le clavier virtuel, après un envoi partiel).
    pub fn waker(&self) -> Waker {
        Waker(self.orders.clone())
    }

    /// Exécute `f` sur le fil, avec l'état de la boucle (la connexion, le
    /// siège, les globaux, la poignée de la boucle) : le moyen d'y ajouter
    /// d'autres objets Wayland (le clavier virtuel). `None` si le fil ne
    /// répond pas. Bloquant.
    pub fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut LoopState) -> R + Send + 'static,
    ) -> Option<R> {
        self.ask(|reply| {
            Order::Run(Box::new(move |state| {
                let _ = reply.send(f(state));
            }))
        })
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

const _: fn() = || {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<Clipboard>();
};

/// La connexion à soi, le premier siège et data-control (ext, sinon wlr),
/// sur le fil `dysflow-saisie`.
fn prepare(device_alive: Arc<AtomicBool>) -> Result<Parts, String> {
    let conn =
        Connection::connect_to_env().map_err(|e| format!("pas de compositeur Wayland : {e}"))?;
    let (globals, queue) = registry_queue_init::<LoopState>(&conn)
        .map_err(|e| format!("registre Wayland illisible : {e}"))?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals
        .bind(&qh, 1..=1, ())
        .map_err(|_| "aucun wl_seat annoncé".to_string())?;
    let manager = if let Ok(m) = globals.bind::<ExtDataControlManagerV1, _, _>(&qh, 1..=1, ()) {
        Manager::Ext(m)
    } else if let Ok(m) = globals.bind::<ZwlrDataControlManagerV1, _, _>(&qh, 1..=2, ()) {
        Manager::Wlr(m)
    } else {
        return Err(
            "ni ext_data_control_manager_v1 ni zwlr_data_control_manager_v1 annoncé".to_string(),
        );
    };
    let device = manager.device(&seat, &qh);
    // `primary_selection` n'existe dans `zwlr-data-control` que depuis la version 2.
    let primary = match &manager {
        Manager::Ext(_) => true,
        Manager::Wlr(m) => m.version() >= 2,
    };
    Ok(Parts {
        conn,
        queue,
        globals,
        seat,
        manager,
        device,
        device_alive,
        primary,
    })
}

/// Ce que `prepare` donne au corps du fil.
struct Parts {
    conn: Connection,
    queue: EventQueue<LoopState>,
    globals: GlobalList,
    seat: wl_seat::WlSeat,
    manager: Manager,
    device: Device,
    device_alive: Arc<AtomicBool>,
    primary: bool,
}

/// Le corps du fil `dysflow-saisie`.
fn run(
    parts: Parts,
    channel: Channel<Order>,
    back: channel::Sender<Order>,
    ready: mpsc::SyncSender<Result<bool, String>>,
) {
    let mut event_loop: EventLoop<'static, LoopState> = match EventLoop::try_new() {
        Ok(event_loop) => event_loop,
        Err(e) => {
            let _ = ready.send(Err(format!("boucle calloop : {e}")));
            return;
        }
    };
    let Parts {
        conn,
        mut queue,
        globals,
        seat,
        manager,
        device,
        device_alive,
        primary,
    } = parts;
    let mut state = LoopState {
        conn: conn.clone(),
        qh: queue.handle(),
        globals,
        seat,
        manager,
        device: Some(device),
        device_alive,
        selection: None,
        primary_selection: None,
        ours: None,
        last_save: Restore::Leave,
        orders: back,
        handle: event_loop.handle(),
        signal: event_loop.get_signal(),
    };
    // La sélection courante arrive avant le premier ordre : sans cet
    // aller-retour, un `save` trop tôt la croirait vide et la remise l'effacerait.
    if let Err(e) = queue.roundtrip(&mut state) {
        let _ = ready.send(Err(format!("aller-retour Wayland : {e}")));
        return;
    }
    if let Err(e) = WaylandSource::new(conn, queue).insert(event_loop.handle()) {
        let _ = ready.send(Err(format!("source Wayland : {}", e.error)));
        return;
    }
    let inserted = event_loop
        .handle()
        .insert_source(channel, |event, _, state: &mut LoopState| match event {
            channel::Event::Msg(order) => state.order(order),
            channel::Event::Closed => state.signal.stop(),
        });
    if let Err(e) = inserted {
        let _ = ready.send(Err(format!("canal des ordres : {}", e.error)));
        return;
    }
    let _ = ready.send(Ok(primary));
    if let Err(e) = event_loop.run(None, &mut state, |_| {}) {
        eprintln!("dysflow: la connexion Wayland de la saisie s'est arrêtée ({e})");
    }
}

/// Notre source, quand elle est (ou était) la sélection.
struct Current {
    data: Arc<SourceData>,
    /// Ce que `save` rend tant qu'elle est la sélection : `None`, ce qu'elle
    /// sert (une copie, une remise) ; `Some`, ce qu'avait l'utilisateur avant
    /// un texte transitoire.
    stands_for: Option<Restore>,
}

/// L'état du fil `dysflow-saisie`.
pub struct LoopState {
    conn: Connection,
    qh: QueueHandle<LoopState>,
    globals: GlobalList,
    seat: wl_seat::WlSeat,
    manager: Manager,
    /// `None` après l'événement `finished` (le siège est parti).
    device: Option<Device>,
    /// Celui de `Clipboard::alive`.
    device_alive: Arc<AtomicBool>,
    /// L'offre de la sélection courante, d'où qu'elle vienne.
    selection: Option<Offer>,
    /// L'offre de la sélection primaire courante.
    primary_selection: Option<Offer>,
    ours: Option<Current>,
    /// Le dernier `save`, pris par le texte transitoire qui le suit (une
    /// seule copie de l'ancien contenu sur le fil). `Leave` avant tout `save`
    /// et une fois pris : un texte transitoire sans `save` ne remet rien.
    last_save: Restore,
    orders: channel::Sender<Order>,
    handle: LoopHandle<'static, LoopState>,
    signal: LoopSignal,
}

impl LoopState {
    /// La connexion du fil (jamais celle de GPUI).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// La file des événements du fil : les objets créés avec elle sont menés ici.
    pub fn queue_handle(&self) -> &QueueHandle<LoopState> {
        &self.qh
    }

    /// Les globaux annoncés au départ.
    pub fn globals(&self) -> &GlobalList {
        &self.globals
    }

    /// Le premier siège annoncé.
    pub fn seat(&self) -> &wl_seat::WlSeat {
        &self.seat
    }

    /// La boucle du fil, pour une minuterie.
    pub fn loop_handle(&self) -> &LoopHandle<'static, LoopState> {
        &self.handle
    }

    fn order(&mut self, order: Order) {
        match order {
            Order::Save(reply) => self.save(reply),
            Order::Saved(restore, reply) => {
                self.last_save = restore.clone();
                let _ = reply.send(restore);
            }
            Order::SetText {
                text,
                transient,
                reply,
            } => {
                let _ = reply.send(self.set_text(&text, transient));
            }
            Order::Read {
                selection,
                pick,
                reply,
            } => self.read(selection, pick, reply),
            Order::Restore {
                restore,
                owned,
                after,
                done,
            } => {
                if after.is_zero() {
                    self.restore(restore, &owned);
                } else {
                    // Reste une course que data-control ne permet pas de fermer :
                    // une copie de l'utilisateur arrivée entre l'`epoll_wait` et
                    // ce rappel (son `cancelled` pas encore lu), ou qui croise
                    // notre `set_selection` chez le compositeur. Le protocole n'a
                    // pas de `set_selection` conditionnel ; c'est la même limite
                    // que le `changeCount` du Mac.
                    let mut pending = Some((restore, owned));
                    let timer = Timer::from_duration(after);
                    let inserted = self.handle.insert_source(timer, move |_, _, state| {
                        if let Some((restore, owned)) = pending.take() {
                            state.restore(restore, &owned);
                        }
                        TimeoutAction::Drop
                    });
                    if let Err(e) = inserted {
                        eprintln!("dysflow: minuterie de la remise : {}", e.error);
                    }
                }
                if let Some(done) = done {
                    let _ = done.send(());
                }
            }
            Order::Run(f) => f(self),
            Order::Wake => {}
            Order::Quit => self.signal.stop(),
        }
    }

    /// Ce que `save` rend si la sélection courante est notre source. Lire
    /// notre propre offre rendrait le texte dicté comme « ancien contenu » :
    /// on rend plutôt ce que la source tient lieu de garder.
    fn stand_in(&self) -> Option<Restore> {
        let current = self.ours.as_ref()?;
        if !current.data.alive.load(Ordering::SeqCst) {
            return None;
        }
        Some(match &current.stands_for {
            Some(restore) => restore.clone(),
            None => Restore::Formats(Saved {
                formats: current
                    .data
                    .formats
                    .iter()
                    .map(|(mime, bytes)| (mime.clone(), bytes.to_vec()))
                    .collect(),
            }),
        })
    }

    fn save(&mut self, reply: mpsc::SyncSender<Restore>) {
        if let Some(restore) = self.stand_in() {
            self.last_save = restore.clone();
            let _ = reply.send(restore);
            return;
        }
        let Some(offer) = &self.selection else {
            self.last_save = Restore::Nothing;
            let _ = reply.send(Restore::Nothing);
            return;
        };
        let offered = offer.mimes();
        let mut pipes = Vec::with_capacity(offered.len());
        for mime in &offered {
            let read = match rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC) {
                Ok((read, write)) => {
                    // La requête copie le descripteur : notre bout d'écriture
                    // se ferme aussitôt, et la lecture finit à la fermeture
                    // du sien par le propriétaire.
                    offer.receive(mime.clone(), write.as_fd());
                    Some(read)
                }
                Err(_) => None,
            };
            pipes.push((mime.clone(), read));
        }
        let _ = self.conn.flush();
        let back = self.orders.clone();
        let spawned = std::thread::Builder::new()
            .name("dysflow-saisie-lecture".into())
            .spawn(move || {
                let read = read_all(pipes, SAVE_DEADLINE, SAVE_LIMIT);
                let restore = what_to_restore(&offered, read);
                if restore == Restore::Leave {
                    eprintln!(
                        "dysflow: l'ancien contenu du presse-papiers n'a pas pu être gardé \
                         (aucun format lu en entier en {} ms) : il ne reviendra pas après le collage",
                        SAVE_DEADLINE.as_millis()
                    );
                }
                let _ = back.send(Order::Saved(restore, reply));
            });
        if spawned.is_err() {
            self.last_save = Restore::Leave;
        }
    }

    /// Demande le type que `pick` choisit (le texte, l'indice secret) dans
    /// `selection` et le lit sur un petit fil : la boucle ne bloque pas, et
    /// sert nos propres sources pendant ce temps.
    fn read(
        &mut self,
        selection: Selection,
        pick: fn(&[String]) -> Option<&'static str>,
        reply: mpsc::SyncSender<Option<Vec<u8>>>,
    ) {
        let offer = match selection {
            Selection::Clipboard => &self.selection,
            Selection::Primary => &self.primary_selection,
        };
        let Some(offer) = offer else {
            let _ = reply.send(None);
            return;
        };
        let Some(mime) = pick(&offer.mimes()) else {
            let _ = reply.send(None);
            return;
        };
        let Ok((read, write)) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC) else {
            let _ = reply.send(None);
            return;
        };
        // La requête copie le descripteur : notre bout d'écriture se ferme
        // aussitôt, et la lecture finit à la fermeture du sien.
        offer.receive(mime.to_string(), write.as_fd());
        drop(write);
        let _ = self.conn.flush();
        // Si le fil ne part pas, `reply` lâché répond `None`.
        let _ = std::thread::Builder::new()
            .name("dysflow-saisie-lecture".into())
            .spawn(move || {
                let read = read_all(
                    vec![(mime.to_string(), Some(read))],
                    READ_DEADLINE,
                    SAVE_LIMIT,
                );
                let bytes = match read.into_iter().next() {
                    Some((_, Ok(bytes))) => Some(bytes),
                    _ => None,
                };
                let _ = reply.send(bytes);
            });
    }

    fn set_text(&mut self, text: &str, transient: bool) -> Result<Owned, String> {
        let bytes: Arc<[u8]> = Arc::from(text.as_bytes());
        let mut formats: Vec<(String, Arc<[u8]>)> = TEXT_MIMES
            .iter()
            .map(|mime| (mime.to_string(), bytes.clone()))
            .collect();
        let stands_for = if transient {
            formats.push((SECRET_HINT.0.to_string(), Arc::from(SECRET_HINT.1)));
            Some(std::mem::replace(&mut self.last_save, Restore::Leave))
        } else {
            None
        };
        self.become_selection(formats, stands_for)
    }

    fn restore(&mut self, restore: Restore, owned: &Owned) {
        let offered = self
            .selection
            .as_ref()
            .map(Offer::mimes)
            .unwrap_or_default();
        if !should_restore(owned.still_ours(), owned.replaced_by_us(), &offered) {
            return;
        }
        match restore {
            Restore::Leave => {}
            Restore::Nothing => {
                if let Some(device) = &self.device {
                    device.set_selection(None);
                }
                take_over(&mut self.ours, None);
                // L'offre de notre texte ne doit plus passer pour la sélection.
                if let Some(offer) = self.selection.take() {
                    offer.destroy();
                }
                let _ = self.conn.flush();
            }
            Restore::Formats(saved) => {
                let formats = saved
                    .formats
                    .into_iter()
                    .map(|(mime, bytes)| (mime, Arc::from(bytes)))
                    .collect();
                if let Err(e) = self.become_selection(formats, None) {
                    eprintln!("dysflow: l'ancien contenu n'a pas pu revenir ({e})");
                }
            }
        }
    }

    /// Une nouvelle source qui sert `formats` devient la sélection.
    fn become_selection(
        &mut self,
        formats: Vec<(String, Arc<[u8]>)>,
        stands_for: Option<Restore>,
    ) -> Result<Owned, String> {
        let Some(device) = &self.device else {
            return Err("plus de data-control pour ce siège".to_string());
        };
        let alive = Arc::new(AtomicBool::new(true));
        let replaced = Arc::new(AtomicBool::new(false));
        let mimes: Vec<String> = formats.iter().map(|(mime, _)| mime.clone()).collect();
        let data = Arc::new(SourceData {
            formats,
            alive: alive.clone(),
            replaced: replaced.clone(),
        });
        let source = self.manager.source(&self.qh, data.clone());
        for mime in mimes {
            source.offer(mime);
        }
        device.set_selection(Some(&source));
        // L'ancienne source, s'il y en a une, recevra aussi `cancelled`.
        take_over(&mut self.ours, Some(Current { data, stands_for }));
        match self.conn.flush() {
            Ok(()) => Ok(Owned { alive, replaced }),
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {
                Ok(Owned { alive, replaced })
            }
            Err(e) => Err(format!("envoi au compositeur : {e}")),
        }
    }

    fn on_selection(&mut self, offer: Option<Offer>) {
        if let Some(old) = self.selection.take() {
            if offer.as_ref().map(Offer::id) != Some(old.id()) {
                old.destroy();
            }
        }
        self.selection = offer;
    }

    fn on_primary(&mut self, offer: Option<Offer>) {
        if let Some(old) = self.primary_selection.take() {
            if offer.as_ref().map(Offer::id) != Some(old.id()) {
                old.destroy();
            }
        }
        self.primary_selection = offer;
    }
}

/// Met `next` à la place de notre source courante, et marque l'ancienne morte
/// aussitôt, sans attendre son `cancelled` : une remise en attente pour elle
/// (la dictée d'avant) ne peut plus écraser le texte qui vient d'être écrit.
fn take_over(slot: &mut Option<Current>, next: Option<Current>) {
    if let Some(old) = std::mem::replace(slot, next) {
        old.data.replaced.store(true, Ordering::SeqCst);
        old.data.alive.store(false, Ordering::SeqCst);
    }
}

/// Ce que sert une de nos sources.
struct SourceData {
    formats: Vec<(String, Arc<[u8]>)>,
    alive: Arc<AtomicBool>,
    /// Celui de `Owned::replaced_by_us`.
    replaced: Arc<AtomicBool>,
}

/// Les types MIME d'une offre, annoncés par ses événements `offer`.
#[derive(Default)]
struct OfferData {
    mimes: Mutex<Vec<String>>,
}

/// Sert un `send` : un petit fil écrit les octets puis ferme le descripteur,
/// sans bloquer la boucle. Un format inconnu ferme le descripteur aussitôt.
fn serve(data: &SourceData, mime: &str, fd: OwnedFd) {
    let Some((_, bytes)) = data.formats.iter().find(|(m, _)| m == mime) else {
        return;
    };
    let bytes = bytes.clone();
    // Si le fil ne part pas, la fermeture lâchée ferme le descripteur.
    let _ = std::thread::Builder::new()
        .name("dysflow-saisie-envoi".into())
        .spawn(move || write_all(&fd, &bytes, SEND_LIMIT));
}

// Les deux protocoles, derrière les mêmes appels.

enum Manager {
    Ext(ExtDataControlManagerV1),
    Wlr(ZwlrDataControlManagerV1),
}

enum Device {
    Ext(ExtDataControlDeviceV1),
    Wlr(ZwlrDataControlDeviceV1),
}

enum Source {
    Ext(ExtDataControlSourceV1),
    Wlr(ZwlrDataControlSourceV1),
}

enum Offer {
    Ext(ExtDataControlOfferV1),
    Wlr(ZwlrDataControlOfferV1),
}

impl Manager {
    fn device(&self, seat: &wl_seat::WlSeat, qh: &QueueHandle<LoopState>) -> Device {
        match self {
            Manager::Ext(m) => Device::Ext(m.get_data_device(seat, qh, ())),
            Manager::Wlr(m) => Device::Wlr(m.get_data_device(seat, qh, ())),
        }
    }

    fn source(&self, qh: &QueueHandle<LoopState>, data: Arc<SourceData>) -> Source {
        match self {
            Manager::Ext(m) => Source::Ext(m.create_data_source(qh, data)),
            Manager::Wlr(m) => Source::Wlr(m.create_data_source(qh, data)),
        }
    }
}

impl Device {
    fn set_selection(&self, source: Option<&Source>) {
        match (self, source) {
            (Device::Ext(d), None) => d.set_selection(None),
            (Device::Wlr(d), None) => d.set_selection(None),
            (Device::Ext(d), Some(Source::Ext(s))) => d.set_selection(Some(s)),
            (Device::Wlr(d), Some(Source::Wlr(s))) => d.set_selection(Some(s)),
            // Une source vient toujours du gestionnaire de son appareil.
            _ => {}
        }
    }
}

impl Source {
    fn offer(&self, mime: String) {
        match self {
            Source::Ext(s) => s.offer(mime),
            Source::Wlr(s) => s.offer(mime),
        }
    }
}

impl Offer {
    fn mimes(&self) -> Vec<String> {
        let data = match self {
            Offer::Ext(o) => o.data::<OfferData>(),
            Offer::Wlr(o) => o.data::<OfferData>(),
        };
        data.map(|d| d.mimes.lock().map(|m| m.clone()).unwrap_or_default())
            .unwrap_or_default()
    }

    fn receive(&self, mime: String, fd: std::os::fd::BorrowedFd<'_>) {
        match self {
            Offer::Ext(o) => o.receive(mime, fd),
            Offer::Wlr(o) => o.receive(mime, fd),
        }
    }

    fn id(&self) -> ObjectId {
        match self {
            Offer::Ext(o) => o.id(),
            Offer::Wlr(o) => o.id(),
        }
    }

    fn destroy(&self) {
        match self {
            Offer::Ext(o) => o.destroy(),
            Offer::Wlr(o) => o.destroy(),
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for LoopState {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for LoopState {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Les objets d'un protocole de data-control, les deux ayant les mêmes
/// événements.
macro_rules! data_control {
    ($variant:ident, $manager:ident, $manager_mod:ident, $device:ident, $device_mod:ident,
     $offer:ident, $offer_mod:ident, $source:ident, $source_mod:ident) => {
        impl Dispatch<$manager, ()> for LoopState {
            fn event(
                _: &mut Self,
                _: &$manager,
                _: $manager_mod::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }

        impl Dispatch<$device, ()> for LoopState {
            fn event(
                state: &mut Self,
                device: &$device,
                event: $device_mod::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $device_mod::Event::Selection { id } => {
                        state.on_selection(id.map(Offer::$variant));
                    }
                    // La sélection primaire (clic du milieu) : « Lire la sélection ».
                    $device_mod::Event::PrimarySelection { id } => {
                        state.on_primary(id.map(Offer::$variant));
                    }
                    $device_mod::Event::Finished => {
                        device.destroy();
                        state.device = None;
                        state.device_alive.store(false, Ordering::SeqCst);
                    }
                    // `data_offer` : l'offre naît par `event_created_child`, ses
                    // types arrivent par ses propres événements.
                    _ => {}
                }
            }

            event_created_child!(LoopState, $device, [
                $device_mod::EVT_DATA_OFFER_OPCODE => ($offer, OfferData::default()),
            ]);
        }

        impl Dispatch<$offer, OfferData> for LoopState {
            fn event(
                _: &mut Self,
                _: &$offer,
                event: $offer_mod::Event,
                data: &OfferData,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer_mod::Event::Offer { mime_type } = event {
                    if let Ok(mut mimes) = data.mimes.lock() {
                        mimes.push(mime_type);
                    }
                }
            }
        }

        impl Dispatch<$source, Arc<SourceData>> for LoopState {
            fn event(
                _: &mut Self,
                source: &$source,
                event: $source_mod::Event,
                data: &Arc<SourceData>,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $source_mod::Event::Send { mime_type, fd } => serve(data, &mime_type, fd),
                    $source_mod::Event::Cancelled => {
                        data.alive.store(false, Ordering::SeqCst);
                        source.destroy();
                    }
                    _ => {}
                }
            }
        }
    };
}

data_control!(
    Ext,
    ExtDataControlManagerV1,
    ext_data_control_manager_v1,
    ExtDataControlDeviceV1,
    ext_data_control_device_v1,
    ExtDataControlOfferV1,
    ext_data_control_offer_v1,
    ExtDataControlSourceV1,
    ext_data_control_source_v1
);
data_control!(
    Wlr,
    ZwlrDataControlManagerV1,
    zwlr_data_control_manager_v1,
    ZwlrDataControlDeviceV1,
    zwlr_data_control_device_v1,
    ZwlrDataControlOfferV1,
    zwlr_data_control_offer_v1,
    ZwlrDataControlSourceV1,
    zwlr_data_control_source_v1
);

// Les tubes, sans Wayland : s'essaient avec de vrais tubes locaux.

fn set_nonblocking(fd: impl AsFd) -> rustix::io::Result<()> {
    let flags = rustix::fs::fcntl_getfl(&fd)?;
    rustix::fs::fcntl_setfl(&fd, flags | rustix::fs::OFlags::NONBLOCK)
}

/// Attend que `fd` soit prêt pour `flags` avant `end` ; faux à l'échéance.
fn wait(fd: impl AsFd, flags: PollFlags, end: Instant) -> bool {
    let left = end.saturating_duration_since(Instant::now());
    let Ok(timeout) = Timespec::try_from(left) else {
        return false;
    };
    if left.is_zero() {
        return false;
    }
    let mut fds = [PollFd::new(&fd, flags)];
    match poll(&mut fds, Some(&timeout)) {
        Ok(n) => n > 0,
        Err(Errno::INTR) => true,
        Err(_) => false,
    }
}

/// Écrit `bytes` en entier dans `fd` en au plus `limit` ; faux sinon (lecteur
/// parti, trop lent). Le descripteur se ferme quand l'appelant le lâche.
fn write_all(fd: &OwnedFd, bytes: &[u8], limit: Duration) -> bool {
    if set_nonblocking(fd).is_err() {
        return false;
    }
    let end = Instant::now() + limit;
    let mut rest = bytes;
    while !rest.is_empty() {
        match rustix::io::write(fd, rest) {
            Ok(n) => rest = &rest[n..],
            Err(Errno::INTR) => {}
            Err(Errno::AGAIN) => {
                if !wait(fd, PollFlags::OUT, end) {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    true
}

/// Lit chaque tube jusqu'à sa fin, en au plus `deadline` au total et `limit`
/// octets tous formats confondus. Un tube absent (`None`) ou illisible :
/// `Failed` ; pas fini à l'échéance : `TooSlow` ; au-delà de la limite :
/// `TooBig` pour tout ce qui n'est pas fini.
fn read_all(
    pipes: Vec<(String, Option<OwnedFd>)>,
    deadline: Duration,
    limit: usize,
) -> Vec<(String, Result<Vec<u8>, ReadError>)> {
    let end = Instant::now() + deadline;
    let mut mimes = Vec::with_capacity(pipes.len());
    let mut fds = Vec::with_capacity(pipes.len());
    let mut done: Vec<Option<Result<(), ReadError>>> = Vec::with_capacity(pipes.len());
    for (mime, fd) in pipes {
        let fd = fd.filter(|fd| set_nonblocking(fd).is_ok());
        done.push(match fd {
            Some(_) => None,
            None => Some(Err(ReadError::Failed)),
        });
        mimes.push(mime);
        fds.push(fd);
    }
    let mut bytes: Vec<Vec<u8>> = vec![Vec::new(); fds.len()];
    let mut total = 0usize;
    let mut buf = vec![0u8; CHUNK];
    'reading: loop {
        let open: Vec<(usize, &OwnedFd)> = fds
            .iter()
            .enumerate()
            .filter(|(i, _)| done[*i].is_none())
            .filter_map(|(i, fd)| fd.as_ref().map(|fd| (i, fd)))
            .collect();
        if open.is_empty() {
            break;
        }
        let left = end.saturating_duration_since(Instant::now());
        let timeout = match Timespec::try_from(left) {
            Ok(timeout) if !left.is_zero() => timeout,
            _ => {
                for (i, _) in open {
                    done[i] = Some(Err(ReadError::TooSlow));
                }
                break;
            }
        };
        let mut polled: Vec<PollFd<'_>> = open
            .iter()
            .map(|(_, fd)| PollFd::new(*fd, PollFlags::IN))
            .collect();
        match poll(&mut polled, Some(&timeout)) {
            Ok(_) => {}
            Err(Errno::INTR) => continue,
            Err(_) => {
                for (i, _) in open {
                    done[i] = Some(Err(ReadError::Failed));
                }
                break;
            }
        }
        let ready: Vec<(usize, &OwnedFd)> = open
            .iter()
            .zip(&polled)
            .filter(|(_, p)| !p.revents().is_empty())
            .map(|(&(i, fd), _)| (i, fd))
            .collect();
        drop(polled);
        for (i, fd) in ready {
            loop {
                match rustix::io::read(fd, &mut buf[..]) {
                    Ok(0) => {
                        done[i] = Some(Ok(()));
                        break;
                    }
                    Ok(n) => {
                        total += n;
                        if total > limit {
                            for d in done.iter_mut().filter(|d| d.is_none()) {
                                *d = Some(Err(ReadError::TooBig));
                            }
                            break 'reading;
                        }
                        bytes[i].extend_from_slice(&buf[..n]);
                    }
                    Err(Errno::AGAIN) => break,
                    Err(Errno::INTR) => {}
                    Err(_) => {
                        done[i] = Some(Err(ReadError::Failed));
                        break;
                    }
                }
            }
        }
    }
    mimes
        .into_iter()
        .zip(bytes)
        .zip(done)
        .map(|((mime, bytes), done)| {
            let read = match done {
                Some(Ok(())) => Ok(bytes),
                Some(Err(e)) => Err(e),
                None => Err(ReadError::TooSlow),
            };
            (mime, read)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::pipe::{pipe_with, PipeFlags};

    fn pipe() -> (OwnedFd, OwnedFd) {
        pipe_with(PipeFlags::CLOEXEC).unwrap()
    }

    fn s(x: &str) -> String {
        x.to_string()
    }

    fn ours(text: &str) -> (Current, Owned) {
        let alive = Arc::new(AtomicBool::new(true));
        let replaced = Arc::new(AtomicBool::new(false));
        let data = Arc::new(SourceData {
            formats: vec![(s("text/plain"), Arc::from(text.as_bytes()))],
            alive: alive.clone(),
            replaced: replaced.clone(),
        });
        (
            Current {
                data,
                stands_for: None,
            },
            Owned { alive, replaced },
        )
    }

    #[test]
    fn our_next_source_ends_the_previous_one_at_once() {
        let mut slot = None;
        let (first, first_owned) = ours("dictée 1");
        take_over(&mut slot, Some(first));
        assert!(first_owned.still_ours());
        let (second, second_owned) = ours("dictée 2");
        take_over(&mut slot, Some(second));
        // Sans attendre le `cancelled` du compositeur : la remise en attente
        // de la dictée 1 ne peut plus écraser la dictée 2.
        assert!(!first_owned.still_ours());
        // Remplacée par nous : un gardien de presse-papiers ne la fera pas
        // passer pour la nôtre (Ruling 10).
        assert!(first_owned.replaced_by_us());
        assert!(second_owned.still_ours());
        assert!(!second_owned.replaced_by_us());
        take_over(&mut slot, None);
        assert!(!second_owned.still_ours());
        assert!(slot.is_none());
    }

    #[test]
    fn every_pipe_closed_by_its_writer_is_read_whole() {
        let (r1, w1) = pipe();
        let (r2, w2) = pipe();
        rustix::io::write(&w1, b"abc").unwrap();
        rustix::io::write(&w2, &[1, 2, 3, 4]).unwrap();
        drop((w1, w2));
        let read = read_all(
            vec![(s("text/plain"), Some(r1)), (s("image/png"), Some(r2))],
            Duration::from_millis(300),
            1024,
        );
        assert_eq!(
            read,
            vec![
                (s("text/plain"), Ok(b"abc".to_vec())),
                (s("image/png"), Ok(vec![1, 2, 3, 4])),
            ]
        );
    }

    #[test]
    fn a_writer_that_never_closes_is_too_slow_and_the_deadline_holds() {
        let (r1, w1) = pipe();
        let (r2, w2) = pipe();
        rustix::io::write(&w1, b"abc").unwrap();
        drop(w1);
        let start = Instant::now();
        let read = read_all(
            vec![(s("text/plain"), Some(r1)), (s("image/png"), Some(r2))],
            Duration::from_millis(50),
            1024,
        );
        let took = start.elapsed();
        drop(w2);
        assert_eq!(read[0], (s("text/plain"), Ok(b"abc".to_vec())));
        assert_eq!(read[1], (s("image/png"), Err(ReadError::TooSlow)));
        assert!(took >= Duration::from_millis(50), "{took:?}");
        assert!(took < Duration::from_secs(2), "{took:?}");
    }

    #[test]
    fn the_limit_counts_every_format_together() {
        let (r1, w1) = pipe();
        let (r2, w2) = pipe();
        rustix::io::write(&w1, &[0; 6]).unwrap();
        rustix::io::write(&w2, &[0; 6]).unwrap();
        drop((w1, w2));
        let read = read_all(
            vec![(s("a"), Some(r1)), (s("b"), Some(r2))],
            Duration::from_millis(300),
            10,
        );
        assert!(
            read.iter().any(|(_, r)| *r == Err(ReadError::TooBig)),
            "{read:?}"
        );
        let too_big: Vec<String> = read
            .iter()
            .filter(|(_, r)| *r == Err(ReadError::TooBig))
            .map(|(m, _)| m.clone())
            .collect();
        // Ruling 9 : les formats lus en entier reviennent, jamais un format tronqué.
        match what_to_restore(&[s("a"), s("b")], read) {
            Restore::Formats(saved) => {
                for (mime, bytes) in &saved.formats {
                    assert!(!too_big.contains(mime), "{mime} tronqué");
                    assert_eq!(bytes.len(), 6, "{mime} entier");
                }
            }
            Restore::Leave => {}
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_missing_pipe_failed() {
        let read = read_all(vec![(s("a"), None)], Duration::from_millis(50), 10);
        assert_eq!(read, vec![(s("a"), Err(ReadError::Failed))]);
    }

    #[test]
    fn a_send_writes_every_byte_then_closes() {
        let (r, w) = pipe();
        // Plus qu'un tube n'en tient (64 Kio) : l'écriture attend le lecteur.
        let big: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let expected = big.clone();
        let writer = std::thread::spawn(move || {
            let ok = write_all(&w, &big, Duration::from_secs(5));
            drop(w);
            ok
        });
        let read = read_all(vec![(s("a"), Some(r))], Duration::from_secs(5), 1 << 20);
        assert!(writer.join().unwrap());
        assert_eq!(read, vec![(s("a"), Ok(expected))]);
    }

    #[test]
    fn a_reader_that_never_reads_gives_up_at_the_limit() {
        let (r, w) = pipe();
        let big = vec![0u8; 1 << 20];
        let start = Instant::now();
        assert!(!write_all(&w, &big, Duration::from_millis(50)));
        assert!(start.elapsed() < Duration::from_secs(2));
        drop(r);
    }

    #[test]
    fn a_reader_gone_ends_the_send() {
        let (r, w) = pipe();
        drop(r);
        assert!(!write_all(&w, b"abc", Duration::from_secs(5)));
    }
}
