//! L'icône sous Windows : `Shell_NotifyIconW`, en version 4, et son menu
//! contextuel (`TrackPopupMenu`).
//!
//! Tout tourne sur le fil `dysflow-tray`, avec sa propre boucle `GetMessageW`,
//! indépendante de celle de GPUI. Le fil tient une fenêtre de haut niveau
//! cachée, jamais montrée : une fenêtre `HWND_MESSAGE` ne recevrait ni
//! `TaskbarCreated` (l'Explorateur a redémarré) ni `WM_SETTINGCHANGE`. Le fil
//! de GPUI ne fait que ranger le menu dans un `Mutex` partagé et poster
//! `WM_CLOSE`. La logique (menu, ids, textes, point, dessin) est testée hors
//! Windows, dans `tray` et `tray::icon`.

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NINF_KEY, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    TrackPopupMenu, TranslateMessage, HICON, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON,
    SM_MENUDROPALIGNMENT, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, WM_APP,
    WM_CLOSE, WM_CONTEXTMENU, WM_DPICHANGED, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE,
    WNDCLASSW, WS_OVERLAPPED,
};

use super::{
    action_for, icon, item_id, windows_anchor, windows_label, Removed, TrayAction, TrayEvent,
    TrayEvents, TrayHandle, TrayItem, TrayStatus,
};

/// Le message de rappel de l'icône.
const CALLBACK: u32 = WM_APP + 1;
/// Entrée ou Espace sur l'icône.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
/// L'id de l'icône pour sa fenêtre (la paire fenêtre et id la désigne).
const ICON_ID: u32 = 1;
const TIP: &str = "Dysflow";
const CLASS: &str = "DysflowTray";

// La structure entière (Vista et après, `guidItem` et `hBalloonIcon`
// compris) : `cbSize` dit à l'Explorateur quelle version il lit.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<NOTIFYICONDATAW>() == 976);

/// Partagé entre le fil de GPUI et celui de l'icône.
struct Shared {
    /// Lu à chaque ouverture du menu, et de nouveau pour l'id choisi.
    items: Mutex<Vec<TrayItem>>,
    /// `WM_CLOSE` déjà demandé, ou la fenêtre déjà fermée : ne plus rien
    /// poster (le même `HWND` pourrait désigner une autre fenêtre plus tard).
    closing: AtomicBool,
}

impl Shared {
    fn items(&self) -> std::sync::MutexGuard<'_, Vec<TrayItem>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Handle {
    /// La fenêtre cachée, en entier : un `HWND` n'est pas `Send`.
    hwnd: isize,
    shared: Arc<Shared>,
    /// Fermé quand le fil a fait `NIM_DELETE`.
    removed: Mutex<Option<mpsc::Receiver<()>>>,
}

impl TrayHandle for Handle {
    fn set_menu(&self, items: Vec<TrayItem>) {
        *self.shared.items() = items;
    }

    fn remove(&self) -> Removed {
        if !self.shared.closing.swap(true, Ordering::SeqCst) {
            // Échoue si le fil est déjà fini : l'émetteur est alors lâché.
            unsafe { PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0) };
        }
        Removed(
            self.removed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        )
    }
}

/// Sans `remove`, l'icône partirait quand même : sinon, une icône fantôme
/// resterait jusqu'au survol.
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

pub(super) fn start(
    items: Vec<TrayItem>,
    events: TrayEvents,
) -> (Option<Box<dyn TrayHandle>>, TrayStatus) {
    let shared = Arc::new(Shared {
        items: Mutex::new(items),
        closing: AtomicBool::new(false),
    });
    let (ready, window) = mpsc::channel();
    let (gone, removed) = mpsc::channel();
    let thread_shared = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("dysflow-tray".into())
        .spawn(move || run(thread_shared, events, ready, gone));
    if let Err(err) = spawned {
        eprintln!("dysflow: pas d'icône de notification ({err})");
        return (None, TrayStatus::Gone);
    }
    // La fenêtre cachée est créée en un instant, sans attendre l'Explorateur
    // (`NIM_ADD` vient après) : on l'attend pour que `remove` ait sa cible.
    match window.recv() {
        Ok(Some(hwnd)) => {
            let handle = Handle {
                hwnd,
                shared,
                removed: Mutex::new(Some(removed)),
            };
            (Some(Box::new(handle)), TrayStatus::Starting)
        }
        _ => {
            eprintln!("dysflow: pas d'icône de notification (fenêtre cachée impossible)");
            (None, TrayStatus::Gone)
        }
    }
}

/// L'état du fil de l'icône, lu par `window_proc`. Les champs qui changent
/// sont des `Cell` : `TrackPopupMenu` et `DefWindowProcW` rappellent
/// `window_proc` pendant qu'un message est encore traité.
struct State {
    shared: Arc<Shared>,
    events: TrayEvents,
    hinstance: HINSTANCE,
    /// `RegisterWindowMessageW("TaskbarCreated")` ; 0 s'il a échoué.
    taskbar_created: u32,
    icon: Cell<HICON>,
    /// Un clic droit vient d'avoir lieu : le `WM_CONTEXTMENU` qui suit
    /// vient de la souris, pas du clavier.
    right_click: Cell<bool>,
    /// Lâché après `NIM_DELETE` : l'accusé de `remove`.
    gone: Cell<Option<mpsc::Sender<()>>>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn run(
    shared: Arc<Shared>,
    events: TrayEvents,
    ready: mpsc::Sender<Option<isize>>,
    gone: mpsc::Sender<()>,
) {
    let class = wide(CLASS);
    let title = wide(TIP);
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(null()) };
    let taskbar_created = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
    let state = Rc::new(State {
        shared: shared.clone(),
        events: events.clone(),
        hinstance,
        taskbar_created,
        icon: Cell::new(make_icon(hinstance)),
        right_click: Cell::new(false),
        gone: Cell::new(Some(gone)),
    });
    STATE.with(|s| *s.borrow_mut() = Some(state.clone()));

    let window_class = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
    };
    // Déjà enregistrée par un `start` précédent du processus : la même
    // classe sert, `CreateWindowExW` dira si elle manque.
    unsafe { RegisterClassW(&window_class) };
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        )
    };
    if hwnd.is_null() {
        let _ = ready.send(None);
        finish(&state);
        return;
    }
    let _ = ready.send(Some(hwnd as isize));

    let status = add_icon(hwnd, &state);
    notify(&events, TrayEvent::Status(status));

    let mut msg = MSG::default();
    loop {
        // 0 : `WM_QUIT` ; -1 : une erreur.
        let got = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if got == 0 || got == -1 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Déjà fait par `WM_CLOSE` ; sorti sur une erreur, l'icône part quand même.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd)) };
    finish(&state);
    if !shared.closing.swap(true, Ordering::SeqCst) {
        // Fermée par un autre que `remove` (taskkill poste `WM_CLOSE` aux
        // fenêtres de haut niveau) : l'app saura qu'il n'y a plus d'icône.
        notify(&events, TrayEvent::Status(TrayStatus::Gone));
    }
}

/// Lâche l'accusé, rend le dessin et oublie l'état du fil.
fn finish(state: &State) {
    drop(state.gone.take());
    let icon = state.icon.replace(null_mut());
    if !icon.is_null() {
        unsafe { DestroyIcon(icon) };
    }
    STATE.with(|s| s.borrow_mut().take());
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // L'`Rc` est cloné : aucun emprunt ne reste pendant le traitement, qui
    // peut rappeler cette fonction (le menu a sa propre boucle).
    let Some(state) = STATE.with(|s| s.borrow().clone()) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        CALLBACK => {
            on_callback(hwnd, &state, wparam, lparam);
            0
        }
        WM_DPICHANGED | WM_SETTINGCHANGE => {
            refresh_icon(hwnd, &state);
            0
        }
        WM_CLOSE => {
            unsafe { Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd)) };
            drop(state.gone.take());
            unsafe {
                DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            0
        }
        // Un message enregistré n'est pas une constante : hors du `match`.
        _ if state.taskbar_created != 0 && msg == state.taskbar_created => {
            // Une diffusion sans vrai redémarrage de l'Explorateur (ou une
            // seconde) trouverait l'icône encore là : `NIM_ADD` échouerait et
            // dirait `Gone` à tort. Résultat ignoré : souvent, rien à retirer.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd)) };
            let status = add_icon(hwnd, &state);
            notify(&state.events, TrayEvent::Status(status));
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Le rappel en version 4 : l'événement est le mot bas de `lParam`, le point
/// de l'événement est dans `wParam`.
fn on_callback(hwnd: HWND, state: &State, wparam: WPARAM, lparam: LPARAM) {
    let event = (lparam as usize & 0xFFFF) as u32;
    match event {
        // Clic gauche, ou Entrée et Espace sur l'icône.
        NIN_SELECT | NIN_KEYSELECT => {
            state.right_click.set(false);
            notify(&state.events, TrayEvent::Action(TrayAction::ShowReader));
        }
        WM_LBUTTONUP => state.right_click.set(false),
        WM_RBUTTONUP => state.right_click.set(true),
        // Clic droit, Maj+F10 ou touche Menu.
        WM_CONTEXTMENU => {
            // Le drapeau retombe à chaque `WM_CONTEXTMENU`.
            let at = if state.right_click.replace(false) {
                cursor().unwrap_or_else(|| windows_anchor(wparam))
            } else {
                // Au clavier, le curseur peut être n'importe où : l'ancre de
                // l'icône.
                windows_anchor(wparam)
            };
            show_menu(hwnd, state, at);
        }
        _ => {}
    }
}

/// Un appel à `events` : une panique de l'app ne traverse pas `window_proc`
/// (une panique dans une fonction `extern "system"` arrête le processus).
fn notify(events: &TrayEvents, event: TrayEvent) {
    let call = std::panic::catch_unwind(AssertUnwindSafe(|| events(event)));
    if call.is_err() {
        eprintln!("dysflow: l'événement de l'icône de notification a paniqué");
    }
}

fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

fn show_menu(hwnd: HWND, state: &State, (x, y): (i32, i32)) {
    // Copie : le `Mutex` n'est pas gardé pendant la boucle du menu.
    let items = state.shared.items().clone();
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    for (index, item) in items.iter().enumerate() {
        match item {
            TrayItem::Action { label, enabled, .. } => {
                let text = wide(&windows_label(label));
                let flags = if *enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                unsafe { AppendMenuW(menu, flags, item_id(index) as usize, text.as_ptr()) };
            }
            TrayItem::Separator => unsafe {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            },
        }
    }
    let chosen = unsafe {
        // Sans fenêtre au premier plan, le menu ne se fermerait pas sur un
        // clic ailleurs.
        SetForegroundWindow(hwnd);
        // Le menu s'ouvre à gauche du point si le système le veut (réglage
        // « droitier ou gaucher » de la tablette).
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) != 0 {
            TPM_RIGHTALIGN
        } else {
            TPM_LEFTALIGN
        };
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | align;
        let chosen = TrackPopupMenu(menu, flags, x, y, 0, hwnd, null());
        // Le conseil de Microsoft : un message pour que le menu se ferme
        // bien la fois suivante.
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    // 0 : rien de choisi. Les lignes du moment : une ligne grisée entre-temps
    // ne fait rien.
    let action = action_for(&state.shared.items(), chosen);
    if let Some(action) = action {
        notify(&state.events, TrayEvent::Action(action));
    }
}

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// `NIM_ADD` puis `NIM_SETVERSION` : `Shown`, ou `Gone` si l'Explorateur
/// n'est pas là (il enverra `TaskbarCreated` en arrivant).
fn add_icon(hwnd: HWND, state: &State) -> TrayStatus {
    let mut data = notify_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = state.icon.get();
    for (slot, unit) in data.szTip.iter_mut().zip(TIP.encode_utf16()) {
        *slot = unit;
    }
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        return TrayStatus::Gone;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
    TrayStatus::Shown
}

/// Le dessin à la taille du moment (l'échelle a pu changer).
fn refresh_icon(hwnd: HWND, state: &State) {
    let fresh = make_icon(state.hinstance);
    if fresh.is_null() {
        return;
    }
    let mut data = notify_data(hwnd);
    data.uFlags = NIF_ICON;
    data.hIcon = fresh;
    // Échoue si l'icône n'est pas là : le prochain `NIM_ADD` prendra `fresh`.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    let old = state.icon.replace(fresh);
    if !old.is_null() {
        unsafe { DestroyIcon(old) };
    }
}

/// `CreateIcon` à `SM_CXSMICON` ; nul s'il échoue (l'icône est alors
/// ajoutée sans dessin).
fn make_icon(hinstance: HINSTANCE) -> HICON {
    let img = icon::windows_icon(unsafe { GetSystemMetrics(SM_CXSMICON) });
    unsafe {
        CreateIcon(
            hinstance,
            img.side,
            img.side,
            1,
            32,
            img.and_mask.as_ptr(),
            img.bgra.as_ptr(),
        )
    }
}
