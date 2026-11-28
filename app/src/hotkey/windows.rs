//! La prise directe du raccourci sous Windows : `RegisterHotKey` sur un fil
//! à soi par prise, qui dort dans `GetMessageW` jusqu'à un appui
//! (`WM_HOTKEY`) ou à sa fin (`WM_QUIT`, posté par le `Drop`). Aucun réveil
//! à vide.

use super::{grab_error, Grab, GrabError, Grabber, Hotkey};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT,
};

// Le 1409 écrit à la main dans `mod.rs` (`grab_error`) est bien celui de
// `windows-sys`.
const _: () = assert!(
    windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED
        == super::ERROR_HOTKEY_ALREADY_REGISTERED
);

/// Le prochain numéro de prise ; `RegisterHotKey` veut, pour une app, un
/// numéro de `0x0000` à `0xBFFF`, unique dans le processus.
static NEXT_ID: AtomicU32 = AtomicU32::new(0);

fn next_id() -> i32 {
    (NEXT_ID.fetch_add(1, Ordering::Relaxed) % 0xC000) as i32
}

/// Les prises de Windows, chacune sur son fil.
#[derive(Clone, Copy, Default)]
pub struct SystemGrabber;

impl Grabber for SystemGrabber {
    fn grab(
        &self,
        combo: Hotkey,
        pressed: async_channel::Sender<Hotkey>,
    ) -> Result<Box<dyn Grab>, GrabError> {
        let id = next_id();
        let (done, result) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("dysflow-hotkey".into())
            .spawn(move || hold(id, combo, pressed, done))
            .map_err(|e| GrabError::Failed(e.to_string()))?;
        match result.recv() {
            Ok(Ok(thread_id)) => Ok(Box::new(SystemGrab { thread_id })),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(GrabError::Failed("hotkey thread ended".into())),
        }
    }
}

/// La vie du fil : file de messages, prise, puis l'attente des appuis.
fn hold(
    id: i32,
    combo: Hotkey,
    pressed: async_channel::Sender<Hotkey>,
    done: mpsc::SyncSender<Result<u32, GrabError>>,
) {
    let (mods, vk) = combo.virtual_key();
    // SAFETY : `msg` est un `MSG` à nous, valide pour l'écriture ; les
    // appels ne portent que sur la file du fil courant (fenêtre nulle).
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Crée la file de messages du fil avant de dire « prise », pour que
        // le `PostThreadMessageW` du `Drop` l'atteigne toujours.
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        if RegisterHotKey(std::ptr::null_mut(), id, mods, vk) == 0 {
            let code = GetLastError();
            let _ = done.send(Err(grab_error(code)));
            return;
        }
        if done.send(Ok(GetCurrentThreadId())).is_err() {
            // `grab` n'attend plus (il a paniqué) : aucune `SystemGrab`
            // n'existe, aucun `WM_QUIT` ne viendra.
            UnregisterHotKey(std::ptr::null_mut(), id);
            return;
        }
        // Le fil ne finit qu'au `WM_QUIT` du `Drop` : tant que la
        // `SystemGrab` vit, son numéro de fil reste le nôtre et ne peut être
        // réattribué à un autre fil (celui de GPUI, de la zone de
        // notification, d'une autre app).
        loop {
            match GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) {
                0 => break, // `WM_QUIT`.
                -1 => {
                    // Impossible ici : -1 ne vient que d'une fenêtre ou d'un
                    // `MSG` invalides, et la fenêtre est nulle, `msg` à nous.
                    // Le redemander tournerait à vide : la touche est
                    // rendue, puis le fil dort pour toujours (il ne coûte
                    // que sa pile) afin que son numéro reste à lui.
                    UnregisterHotKey(std::ptr::null_mut(), id);
                    loop {
                        std::thread::park();
                    }
                }
                _ => {
                    if msg.message == WM_HOTKEY && msg.wParam == id as usize {
                        // Canal non borné : l'envoi ne bloque pas. Un
                        // récepteur parti est ignoré : finir ici rendrait
                        // notre numéro de fil à Windows avant le `Drop`.
                        let _ = pressed.send_blocking(combo);
                    }
                }
            }
        }
        UnregisterHotKey(std::ptr::null_mut(), id);
    }
}

/// Une prise vivante : son `Drop` demande au fil de finir, sans l'attendre.
struct SystemGrab {
    thread_id: u32,
}

impl Grab for SystemGrab {}

impl Drop for SystemGrab {
    fn drop(&mut self) {
        // SAFETY : un message posté à un fil dont le numéro est encore le
        // sien : le fil de la prise ne finit qu'à ce `WM_QUIT` (voir
        // `hold`), il ne peut donc pas viser un autre fil.
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
    }
}
