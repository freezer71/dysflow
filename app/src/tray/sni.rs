//! L'icône sous Linux : un StatusNotifierItem et son menu
//! `com.canonical.dbusmenu`, sur le bus de session (zbus).
//!
//! Tout tourne sur le fil `dysflow-tray` ; les appels de méthode D-Bus passent
//! par l'exécuteur interne de zbus. Le fil de GPUI n'envoie que des commandes,
//! par un canal. La forme du menu vient de `tray::dbusmenu`, testée hors Linux.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};

use futures_lite::future;
use futures_lite::StreamExt;
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::Connection;

use super::dbusmenu::{self, Node, Prop};
use super::{
    action_for, icon, Removed, TrayAction, TrayEvent, TrayEvents, TrayHandle, TrayItem, TrayStatus,
};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// Une image de StatusNotifierItem (`(iiay)`) : largeur, hauteur, octets
/// ARGB32.
type Pixmap = (i32, i32, Vec<u8>);

/// Le `ToolTip` de StatusNotifierItem (`(sa(iiay)ss)`) : nom d'icône,
/// images, titre, texte.
type ToolTip = (String, Vec<Pixmap>, String, String);

enum Command {
    SetMenu(Vec<TrayItem>),
    Remove,
}

struct Handle {
    commands: async_channel::Sender<Command>,
    /// Fermé quand le fil a fermé la connexion : l'objet n'est plus sur le bus.
    removed: Mutex<Option<mpsc::Receiver<()>>>,
}

impl TrayHandle for Handle {
    fn set_menu(&self, items: Vec<TrayItem>) {
        // Le canal n'est fermé que si le fil est fini : plus d'icône à changer.
        let _ = self.commands.try_send(Command::SetMenu(items));
    }

    fn remove(&self) -> Removed {
        // Fil déjà fini : l'émetteur est lâché, rien n'attend.
        let _ = self.commands.try_send(Command::Remove);
        Removed(
            self.removed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        )
    }
}

pub(super) fn start(
    items: Vec<TrayItem>,
    events: TrayEvents,
) -> (Option<Box<dyn TrayHandle>>, TrayStatus) {
    let (commands, received) = async_channel::unbounded();
    let (gone, removed) = mpsc::channel();
    let thread_events = events.clone();
    let spawned = std::thread::Builder::new()
        .name("dysflow-tray".into())
        .spawn(move || future::block_on(run(items, thread_events, received, gone)));
    match spawned {
        Ok(_) => {
            let handle = Handle {
                commands,
                removed: Mutex::new(Some(removed)),
            };
            (Some(Box::new(handle)), TrayStatus::Starting)
        }
        Err(err) => {
            eprintln!("dysflow: pas d'icône de notification ({err})");
            (None, TrayStatus::Gone)
        }
    }
}

/// `gone` est lâché en sortant : après la fermeture de la connexion, ou tout
/// de suite si elle n'a pu s'ouvrir.
async fn run(
    items: Vec<TrayItem>,
    events: TrayEvents,
    commands: async_channel::Receiver<Command>,
    gone: mpsc::Sender<()>,
) {
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let conn = match connect(&name, items, events.clone()).await {
        Ok(conn) => conn,
        Err(err) => {
            eprintln!("dysflow: pas d'icône de notification ({err})");
            events(TrayEvent::Status(TrayStatus::Gone));
            return;
        }
    };
    if let Err(err) = serve(&conn, &name, &events, &commands).await {
        eprintln!("dysflow: icône de notification perdue ({err})");
        events(TrayEvent::Status(TrayStatus::Gone));
    }
    // Fermer la connexion retire l'objet du bus : l'hôte retire l'icône.
    let _ = conn.close().await;
    drop(gone);
}

async fn connect(name: &str, items: Vec<TrayItem>, events: TrayEvents) -> zbus::Result<Connection> {
    let item = Item {
        events: events.clone(),
        pixmaps: icon::sni_pixmaps(),
    };
    let menu = Menu {
        items,
        revision: 1,
        events,
    };
    zbus::connection::Builder::session()?
        .name(name)?
        .serve_at(ITEM_PATH, item)?
        .serve_at(MENU_PATH, menu)?
        .build()
        .await
}

enum Wake {
    Command(Option<Command>),
    Owner(Option<fdo::NameOwnerChanged>),
    Host(Option<StatusNotifierHostRegistered>),
    HostGone(Option<StatusNotifierHostUnregistered>),
}

/// Suit le veilleur et les commandes jusqu'à `Remove` (ou la fin du
/// `TrayHandle`). Une erreur : la connexion est perdue.
async fn serve(
    conn: &Connection,
    name: &str,
    events: &TrayEvents,
    commands: &async_channel::Receiver<Command>,
) -> zbus::Result<()> {
    let bus = fdo::DBusProxy::new(conn).await?;
    let mut owners = bus
        .receive_name_owner_changed_with_args(&[(0, WATCHER)])
        .await?;
    // Sans cache : la lecture qui suit un enregistrement doit aller au veilleur.
    let watcher = WatcherProxy::builder(conn)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    let mut hosts = watcher.receive_status_notifier_host_registered().await?;
    // KDE : kded (le veilleur) survit à plasmashell (l'hôte). Sans ce signal,
    // l'icône disparaîtrait sans que l'app le sache.
    let mut hosts_gone = watcher.receive_status_notifier_host_unregistered().await?;
    events(TrayEvent::Status(register(&watcher, name).await));

    loop {
        let wake = future::or(
            async { Wake::Command(commands.recv().await.ok()) },
            future::or(
                async { Wake::Owner(owners.next().await) },
                future::or(async { Wake::Host(hosts.next().await) }, async {
                    Wake::HostGone(hosts_gone.next().await)
                }),
            ),
        )
        .await;
        match wake {
            Wake::Command(Some(Command::SetMenu(items))) => set_menu(conn, items).await?,
            Wake::Command(Some(Command::Remove) | None) => return Ok(()),
            Wake::Owner(Some(change)) => {
                let status = if change.args()?.new_owner().is_some() {
                    register(&watcher, name).await
                } else {
                    TrayStatus::Gone
                };
                events(TrayEvent::Status(status));
            }
            Wake::Host(Some(_)) => events(TrayEvent::Status(TrayStatus::Shown)),
            // Un autre hôte peut rester : on relit plutôt que de conclure.
            Wake::HostGone(Some(_)) => events(TrayEvent::Status(host_status(&watcher).await)),
            Wake::Owner(None) | Wake::Host(None) | Wake::HostGone(None) => {
                return Err(zbus::Error::Failure("le bus de session s'est fermé".into()))
            }
        }
    }
}

/// S'enregistre auprès du veilleur : `Shown` s'il a un hôte, `Gone` sinon (ou
/// sans veilleur).
async fn register(watcher: &WatcherProxy<'_>, name: &str) -> TrayStatus {
    if watcher.register_status_notifier_item(name).await.is_err() {
        return TrayStatus::Gone;
    }
    host_status(watcher).await
}

/// `Shown` si le veilleur a un hôte, `Gone` sinon ou s'il ne répond pas.
async fn host_status(watcher: &WatcherProxy<'_>) -> TrayStatus {
    match watcher.is_status_notifier_host_registered().await {
        Ok(true) => TrayStatus::Shown,
        _ => TrayStatus::Gone,
    }
}

async fn set_menu(conn: &Connection, items: Vec<TrayItem>) -> zbus::Result<()> {
    let menu = conn.object_server().interface::<_, Menu>(MENU_PATH).await?;
    let revision = {
        let mut menu = menu.get_mut().await;
        menu.items = items;
        menu.revision = menu.revision.wrapping_add(1);
        menu.revision
    };
    menu.layout_updated(revision, 0).await
}

#[zbus::proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher",
    gen_blocking = false
)]
trait Watcher {
    fn register_status_notifier_item(&self, service: &str) -> zbus::Result<()>;

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> zbus::Result<bool>;

    #[zbus(signal)]
    fn status_notifier_host_registered(&self) -> zbus::Result<()>;

    #[zbus(signal)]
    fn status_notifier_host_unregistered(&self) -> zbus::Result<()>;
}

/// L'icône (`org.kde.StatusNotifierItem`).
struct Item {
    events: TrayEvents,
    /// Rendues une fois : l'hôte relit la propriété à chaque affichage.
    pixmaps: Vec<Pixmap>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> String {
        "ApplicationStatus".into()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        "dysflow-app".into()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        "Dysflow".into()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "Active".into()
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        self.pixmaps.clone()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        (String::new(), Vec::new(), "Dysflow".into(), String::new())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    /// Le clic principal ouvre le lecteur.
    fn activate(&self, _x: i32, _y: i32) {
        (self.events)(TrayEvent::Action(TrayAction::ShowReader));
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: String) {}

    /// L'hôte montre `Menu` lui-même.
    fn context_menu(&self, _x: i32, _y: i32) {}
}

/// Le menu (`com.canonical.dbusmenu`).
struct Menu {
    items: Vec<TrayItem>,
    revision: u32,
    events: TrayEvents,
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".into()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "normal".into()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        let root = dbusmenu::layout(&self.items);
        let node = dbusmenu::find(&root, parent_id).ok_or_else(|| unknown(parent_id))?;
        let node = dbusmenu::trimmed(node, recursion_depth, &property_names);
        Ok((self.revision, layout_value(&node)?))
    }

    #[zbus(out_args("properties"))]
    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> fdo::Result<Vec<(i32, HashMap<String, OwnedValue>)>> {
        let root = dbusmenu::layout(&self.items);
        let all;
        let ids = if ids.is_empty() {
            // Une liste vide demande toutes les lignes.
            all = std::iter::once(root.id)
                .chain(root.children.iter().map(|n| n.id))
                .collect::<Vec<_>>();
            &all
        } else {
            &ids
        };
        ids.iter()
            .filter_map(|&id| dbusmenu::find(&root, id))
            .map(|node| {
                let node = dbusmenu::trimmed(node, 0, &property_names);
                Ok((node.id, props_value(&node.props)?))
            })
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> fdo::Result<OwnedValue> {
        let root = dbusmenu::layout(&self.items);
        let node = dbusmenu::find(&root, id).ok_or_else(|| unknown(id))?;
        let (_, prop) = node
            .props
            .iter()
            .find(|(n, _)| *n == name)
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("propriété inconnue : {name}")))?;
        prop_value(prop)
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        self.on_event(id, &event_id);
    }

    #[zbus(out_args("idErrors"))]
    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        let root = dbusmenu::layout(&self.items);
        let mut errors = Vec::new();
        for (id, event_id, _, _) in events {
            if dbusmenu::find(&root, id).is_some() {
                self.on_event(id, &event_id);
            } else {
                errors.push(id);
            }
        }
        errors
    }

    /// Le menu ne change pas à l'ouverture : rien à recharger.
    #[zbus(out_args("needUpdate"))]
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    #[zbus(out_args("updatesNeeded", "idErrors"))]
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

impl Menu {
    fn on_event(&self, id: i32, event_id: &str) {
        if event_id != "clicked" {
            return;
        }
        if let Some(action) = action_for(&self.items, id) {
            (self.events)(TrayEvent::Action(action));
        }
    }
}

fn unknown(id: i32) -> fdo::Error {
    fdo::Error::InvalidArgs(format!("ligne de menu inconnue : {id}"))
}

/// Un nœud en `(i a{sv} av)` ; chaque enfant, la même structure dans une
/// variante.
fn layout_value(node: &Node) -> fdo::Result<Layout> {
    let children = node
        .children
        .iter()
        .map(|child| owned(Value::from(layout_value(child)?)))
        .collect::<fdo::Result<Vec<_>>>()?;
    Ok((node.id, props_value(&node.props)?, children))
}

fn props_value(props: &[(&'static str, Prop)]) -> fdo::Result<HashMap<String, OwnedValue>> {
    props
        .iter()
        .map(|(name, prop)| Ok(((*name).to_owned(), prop_value(prop)?)))
        .collect()
}

fn prop_value(prop: &Prop) -> fdo::Result<OwnedValue> {
    match prop {
        Prop::Str(text) => owned(Value::from(text.clone())),
        Prop::Bool(on) => Ok(OwnedValue::from(*on)),
    }
}

/// Ne peut échouer que pour un descripteur de fichier, absent ici.
fn owned(value: Value<'_>) -> fdo::Result<OwnedValue> {
    value
        .try_into_owned()
        .map_err(|err| fdo::Error::Failed(err.to_string()))
}

// Sans bus : l'introspection et les valeurs se construisent hors connexion.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::menu;
    use std::sync::{Arc, Mutex};
    use zbus::object_server::Interface;
    use zbus::zvariant::Type;

    fn xml(iface: &impl Interface) -> String {
        let mut out = String::new();
        iface.introspect_to_writer(&mut out, 0);
        out
    }

    fn recorder() -> (TrayEvents, Arc<Mutex<Vec<TrayEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        (Arc::new(move |e| sink.lock().unwrap().push(e)), seen)
    }

    #[test]
    fn the_dbus_signatures_are_the_specs() {
        assert_eq!(<(u32, Layout)>::SIGNATURE, "(u(ia{sv}av))");
        let (events, _) = recorder();
        let item = xml(&Item {
            events: events.clone(),
            pixmaps: Vec::new(),
        });
        for property in [
            r#"name="Category" type="s""#,
            r#"name="Id" type="s""#,
            r#"name="Title" type="s""#,
            r#"name="Status" type="s""#,
            r#"name="WindowId" type="i""#,
            r#"name="IconName" type="s""#,
            r#"name="IconPixmap" type="a(iiay)""#,
            r#"name="ToolTip" type="(sa(iiay)ss)""#,
            r#"name="ItemIsMenu" type="b""#,
            r#"name="Menu" type="o""#,
        ] {
            assert!(item.contains(property), "{property} dans {item}");
        }
        for method in ["Activate", "SecondaryActivate", "Scroll", "ContextMenu"] {
            assert!(item.contains(&format!(r#"<method name="{method}">"#)));
        }

        let menu = xml(&Menu {
            items: menu(true, true),
            revision: 1,
            events,
        });
        for part in [
            r#"<method name="GetLayout">"#,
            r#"<arg name="revision" type="u" direction="out"/>"#,
            r#"<arg name="layout" type="(ia{sv}av)" direction="out"/>"#,
            r#"<method name="GetGroupProperties">"#,
            r#"type="a(ia{sv})" direction="out""#,
            r#"<method name="GetProperty">"#,
            r#"<method name="Event">"#,
            r#"<method name="EventGroup">"#,
            r#"<method name="AboutToShow">"#,
            r#"<method name="AboutToShowGroup">"#,
            r#"<signal name="LayoutUpdated">"#,
            r#"name="Version" type="u""#,
            r#"name="TextDirection" type="s""#,
            r#"name="Status" type="s""#,
            r#"name="IconThemePath" type="as""#,
        ] {
            assert!(menu.contains(part), "{part} dans {menu}");
        }
    }

    #[test]
    fn get_layout_wraps_each_child_in_a_variant() {
        let (events, _) = recorder();
        let menu = Menu {
            items: menu(false, true),
            revision: 7,
            events,
        };
        let (revision, (id, props, children)) = menu.get_layout(0, -1, Vec::new()).unwrap();
        assert_eq!((revision, id, children.len()), (7, 0, 6));
        assert!(props.contains_key("children-display"));
        for child in &children {
            assert_eq!(child.value_signature(), "(ia{sv}av)");
        }
        let (_, (_, _, none)) = menu.get_layout(0, 0, Vec::new()).unwrap();
        assert!(none.is_empty());
        let (_, (id, props, _)) = menu.get_layout(2, -1, vec!["enabled".into()]).unwrap();
        assert_eq!(id, 2);
        assert_eq!(props.len(), 1);
        assert_eq!(props["enabled"], OwnedValue::from(false), "Dicter grisé");
        assert!(menu.get_layout(42, -1, Vec::new()).is_err());
        assert!(menu.get_property(1, "label".into()).is_ok());
        assert!(menu.get_property(1, "nope".into()).is_err());
        assert_eq!(
            menu.get_group_properties(Vec::new(), Vec::new())
                .unwrap()
                .len(),
            7
        );
    }

    #[test]
    fn clicks_reach_enabled_actions_only() {
        let (events, seen) = recorder();
        let menu = Menu {
            items: menu(false, true),
            revision: 1,
            events: events.clone(),
        };
        menu.on_event(1, "clicked");
        menu.on_event(2, "clicked"); // Dicter, grisé
        menu.on_event(6, "hovered");
        assert_eq!(
            menu.event_group(vec![
                (6, "clicked".into(), OwnedValue::from(0u32), 0),
                (99, "clicked".into(), OwnedValue::from(0u32), 0)
            ]),
            [99]
        );
        Item {
            events,
            pixmaps: Vec::new(),
        }
        .activate(0, 0);
        assert_eq!(
            *seen.lock().unwrap(),
            [
                TrayEvent::Action(TrayAction::ShowReader),
                TrayEvent::Action(TrayAction::Quit),
                TrayEvent::Action(TrayAction::ShowReader),
            ]
        );
    }
}
