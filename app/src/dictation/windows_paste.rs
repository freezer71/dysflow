//! Le moyen de saisie sous Windows : le texte dicté au presse-papiers, Ctrl+V
//! par `SendInput`, puis l'ancien contenu remis (`RESTORE_DELAY` plus tard,
//! s'il n'a pas changé entre-temps), comme `TextInserter.swift` du Mac et
//! le moyen de Wayland.
//!
//! Le texte transitoire porte les marques de Windows qui le tiennent hors de
//! l'historique (Win+V), du presse-papiers dans le nuage et des
//! gestionnaires de presse-papiers. Les touches ne partent qu'une fois Maj,
//! Alt et Windows relâchés (le raccourci de la dictée est souvent encore
//! tenu) : sinon l'app recevrait Ctrl+Alt+V, et le texte reste seulement
//! copié.
//!
//! Les règles (touches, formats à garder) s'essaient sur tous les systèmes ;
//! le reste est sous `cfg(windows)`.

// Hors de Windows, les règles ne servent qu'aux essais.
#![cfg_attr(not(windows), allow(dead_code))]

use std::time::Duration;

/// Les touches virtuelles de `WinUser.h`.
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;
pub const VK_V: u16 = 0x56;
pub const VK_C: u16 = 0x43;

/// Les touches qui, tenues, changeraient Ctrl+V en un autre raccourci. Ctrl
/// tenu ne gêne pas.
pub const SPOILERS: [u16; 4] = [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];

/// L'attente au plus que Maj, Alt et Windows soient relâchés.
pub const RELEASE_WAIT: Duration = Duration::from_millis(1500);
/// Le pas de cette attente.
pub const RELEASE_POLL: Duration = Duration::from_millis(20);
/// Le délai de remise de l'ancien contenu après Ctrl+V (celui du Mac et de
/// Wayland).
pub const RESTORE_DELAY: Duration = Duration::from_millis(500);
/// Les essais d'ouverture du presse-papiers, qu'une autre app peut tenir un
/// instant.
pub const OPEN_TRIES: u32 = 10;
pub const OPEN_PAUSE: Duration = Duration::from_millis(30);
/// La taille au plus de l'ancien contenu gardé, tous formats confondus.
pub const SAVE_LIMIT: usize = 64 * 1024 * 1024;

/// Les formats du presse-papiers de `WinUser.h`.
pub const CF_TEXT: u32 = 1;
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_OEMTEXT: u32 = 7;
pub const CF_PALETTE: u32 = 9;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_OWNERDISPLAY: u32 = 0x80;
pub const CF_DSPBITMAP: u32 = 0x82;
pub const CF_DSPMETAFILEPICT: u32 = 0x83;
pub const CF_DSPENHMETAFILE: u32 = 0x8E;
pub const CF_GDIOBJFIRST: u32 = 0x300;
pub const CF_GDIOBJLAST: u32 = 0x3FF;

/// Les pas de Ctrl+V : (touche, enfoncée). Ctrl déjà tenu par l'utilisateur
/// n'est ni posé ni relâché (le relâcher le lâcherait sous ses doigts).
pub fn paste_keys(ctrl_held: bool) -> Vec<(u16, bool)> {
    ctrl_chord(VK_V, ctrl_held)
}

/// Les pas de Ctrl + `vk` (Ctrl+V du collage, Ctrl+C de la lecture de la
/// sélection), Ctrl déjà tenu laissé tel quel.
pub fn ctrl_chord(vk: u16, ctrl_held: bool) -> Vec<(u16, bool)> {
    let mut keys = Vec::with_capacity(4);
    if !ctrl_held {
        keys.push((VK_CONTROL, true));
    }
    keys.push((vk, true));
    keys.push((vk, false));
    if !ctrl_held {
        keys.push((VK_CONTROL, false));
    }
    keys
}

/// Vrai si Maj, Alt ou Windows est tenu.
pub fn spoiler_held(is_down: impl Fn(u16) -> bool) -> bool {
    SPOILERS.iter().any(|&vk| is_down(vk))
}

/// Les formats offerts qu'on lit pour les remettre, dans l'ordre offert : les
/// formats à mémoire (`HGLOBAL`), sans ceux que Windows tire d'un autre
/// (le texte ANSI et OEM à côté de l'Unicode). Les formats faits de
/// descripteurs (bitmap, métafichier, palette, objets GDI, contenu dessiné
/// par son propriétaire) ne se copient pas en octets ; le bitmap revient par
/// le DIB que Windows offre à côté.
pub fn formats_to_save(offered: &[u32]) -> Vec<u32> {
    let unicode = offered.contains(&CF_UNICODETEXT);
    offered
        .iter()
        .copied()
        .filter(|&f| {
            !matches!(
                f,
                CF_BITMAP
                    | CF_METAFILEPICT
                    | CF_PALETTE
                    | CF_ENHMETAFILE
                    | CF_OWNERDISPLAY
                    | CF_DSPBITMAP
                    | CF_DSPMETAFILEPICT
                    | CF_DSPENHMETAFILE
            ) && !(CF_GDIOBJFIRST..=CF_GDIOBJLAST).contains(&f)
                && !(unicode && (f == CF_TEXT || f == CF_OEMTEXT))
        })
        .collect()
}

/// Ce qu'on remet après le collage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restore {
    /// Il n'y avait rien : le presse-papiers est vidé.
    Nothing,
    /// Les formats lus en entier, dans l'ordre offert.
    Formats(Vec<(u32, Vec<u8>)>),
    /// Rien de lisible : le texte dicté reste (jamais un contenu tronqué).
    Leave,
}

/// Décide de la remise. `offered` : les formats offerts ; `read` : la
/// lecture de chaque format de `formats_to_save`. Un format illisible ou au
/// delà de `SAVE_LIMIT` (en tout) tombe seul ; aucun format lu : `Leave`.
pub fn what_to_restore(offered: &[u32], read: Vec<(u32, Option<Vec<u8>>)>) -> Restore {
    if offered.is_empty() {
        return Restore::Nothing;
    }
    let mut total = 0usize;
    let mut formats = Vec::new();
    for (format, bytes) in read {
        let Some(bytes) = bytes else { continue };
        if total + bytes.len() > SAVE_LIMIT {
            continue;
        }
        total += bytes.len();
        formats.push((format, bytes));
    }
    if formats.is_empty() {
        Restore::Leave
    } else {
        Restore::Formats(formats)
    }
}

/// Le texte en UTF-16, terminé par un NUL (`CF_UNICODETEXT`).
pub fn utf16_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub use system::WindowsDeliverer;

#[cfg(windows)]
pub(crate) mod system {
    use super::*;
    use crate::dictation::deliver::{Deliverer, Delivery};
    use crate::hotkey::portal::BoxFuture;
    use windows_sys::core::w;
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE,
    };

    /// Le moyen de saisie de Windows : chaque collage, chaque copie, sur un
    /// fil à lui (le presse-papiers et les attentes bloquent).
    #[derive(Clone, Copy, Default)]
    pub struct WindowsDeliverer;

    impl Deliverer for WindowsDeliverer {
        fn paste(&self, text: String) -> BoxFuture<Delivery> {
            on_thread(Delivery::Unreachable, move |reply| paste(&text, reply))
        }

        fn copy(&self, text: String) -> BoxFuture<bool> {
            on_thread(false, move |reply| {
                let copied = Board::new().is_some_and(|b| b.write_text(&text, false).is_ok());
                let _ = reply.try_send(copied);
            })
        }
    }

    /// Lance `work` sur un fil ; sa réponse arrive par `reply`. Un
    /// contrôleur qui lâche la future (`DELIVERY_LIMIT`) ferme le canal :
    /// `reply.is_closed()` le dit au fil.
    fn on_thread<T: Send + 'static>(
        failed: T,
        work: impl FnOnce(&async_channel::Sender<T>) + Send + 'static,
    ) -> BoxFuture<T> {
        let (reply, answer) = async_channel::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("dysflow-saisie".into())
            .spawn(move || work(&reply));
        if let Err(why) = spawned {
            eprintln!("dysflow: le fil de la saisie n'a pas pu partir ({why})");
        }
        Box::pin(async move { answer.recv().await.unwrap_or(failed) })
    }

    /// Le collage. La réponse part dès Ctrl+V envoyé ; la remise se fait
    /// ensuite, sur ce même fil, même si la future a été lâchée.
    fn paste(text: &str, reply: &async_channel::Sender<Delivery>) {
        let abandoned = || reply.is_closed();
        if abandoned() {
            return;
        }
        let Some(board) = Board::new() else {
            let _ = reply.try_send(Delivery::Unreachable);
            return;
        };
        if !wait_for_release() {
            // Maj, Alt ou Windows encore tenu : Ctrl+V deviendrait un autre
            // raccourci. Une copie ordinaire, qui reste pour Ctrl+V.
            let copied = board.write_text(text, false).is_ok();
            let _ = reply.try_send(if copied {
                Delivery::Copied
            } else {
                Delivery::Unreachable
            });
            return;
        }
        let saved = match board.open() {
            Some(open) => open.save(),
            None => {
                let _ = reply.try_send(Delivery::Unreachable);
                return;
            }
        };
        if let Err(why) = board.write_text(text, true) {
            eprintln!("dysflow: le texte dicté n'a pas pu s'écrire au presse-papiers ({why})");
            let _ = reply.try_send(Delivery::Unreachable);
            return;
        }
        // SAFETY : aucun argument ; lit le compteur du presse-papiers.
        let ours = unsafe { GetClipboardSequenceNumber() };
        if abandoned() {
            // Lâché pendant l'écriture : aucune touche, l'ancien contenu
            // revient tout de suite.
            board.restore_if_ours(ours, &saved);
            return;
        }
        let ctrl_held = key_down(VK_CONTROL);
        match send_keys(&paste_keys(ctrl_held)) {
            Ok(()) => {
                let _ = reply.try_send(Delivery::Pasted);
                std::thread::sleep(RESTORE_DELAY);
                board.restore_if_ours(ours, &saved);
            }
            Err(why) => {
                // Le texte reste au presse-papiers, pour Ctrl+V.
                eprintln!("dysflow: le raccourci de collage n'a pas pu partir ({why})");
                let _ = reply.try_send(Delivery::Copied);
            }
        }
    }

    /// Attend, `RELEASE_WAIT` au plus, que Maj, Alt et Windows soient
    /// relâchés ; faux s'ils ne le sont pas.
    pub(crate) fn wait_for_release() -> bool {
        let deadline = std::time::Instant::now() + RELEASE_WAIT;
        loop {
            if !spoiler_held(key_down) {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(RELEASE_POLL);
        }
    }

    pub(crate) fn key_down(vk: u16) -> bool {
        // SAFETY : lit l'état d'une touche ; le bit de poids fort dit
        // « enfoncée ».
        unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
    }

    pub(crate) fn send_keys(keys: &[(u16, bool)]) -> Result<(), String> {
        let inputs: Vec<INPUT> = keys
            .iter()
            .map(|&(vk, down)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            })
            .collect();
        // SAFETY : `inputs` vit pendant l'appel ; sa taille et celle d'un
        // `INPUT` sont celles annoncées.
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }

    /// Le format de la marque de Dysflow, posée avec les marques
    /// transitoires : elles sont alors les siennes (une remise, un texte de
    /// la dictée), pas celles d'un gestionnaire de mots de passe. 0 si
    /// Windows refuse de l'enregistrer.
    pub(crate) fn own_mark() -> u32 {
        // SAFETY : un nom terminé par un NUL.
        unsafe { RegisterClipboardFormatW(w!("DysflowTransient")) }
    }

    /// Une fenêtre à messages seule (jamais montrée) : le presse-papiers
    /// veut un propriétaire pour qu'on y écrive.
    pub(crate) struct Board {
        hwnd: HWND,
    }

    impl Board {
        pub(crate) fn new() -> Option<Board> {
            // SAFETY : la classe prédéfinie « STATIC », parent HWND_MESSAGE :
            // une fenêtre sans affichage, détruite par `Drop` sur ce fil.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    GetModuleHandleW(std::ptr::null()),
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                eprintln!(
                    "dysflow: pas de fenêtre pour le presse-papiers ({})",
                    std::io::Error::last_os_error()
                );
                return None;
            }
            Some(Board { hwnd })
        }

        /// Ouvre le presse-papiers, `OPEN_TRIES` fois au plus.
        pub(crate) fn open(&self) -> Option<Open> {
            for _ in 0..OPEN_TRIES {
                // SAFETY : notre fenêtre, vivante ; fermé par `Open::drop`.
                if unsafe { OpenClipboard(self.hwnd) } != 0 {
                    return Some(Open);
                }
                std::thread::sleep(OPEN_PAUSE);
            }
            eprintln!(
                "dysflow: le presse-papiers ne s'ouvre pas ({})",
                std::io::Error::last_os_error()
            );
            None
        }

        /// Remplace le contenu par le texte ; transitoire, il porte les
        /// marques qui le tiennent hors de l'historique et du nuage.
        fn write_text(&self, text: &str, transient: bool) -> Result<(), String> {
            let open = self.open().ok_or("presse-papiers occupé")?;
            open.empty()?;
            let wide = utf16_nul(text);
            // SAFETY : on lit `wide` comme ses octets, sur sa longueur.
            let bytes =
                unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
            open.set(CF_UNICODETEXT, bytes)?;
            if transient {
                open.mark_transient(true);
            }
            Ok(())
        }

        /// Remet `saved` si le presse-papiers est toujours le nôtre
        /// (`ours`, son compteur après notre écriture).
        fn restore_if_ours(&self, ours: u32, saved: &Restore) {
            // SAFETY : aucun argument.
            if unsafe { GetClipboardSequenceNumber() } != ours {
                return;
            }
            let formats = match saved {
                Restore::Leave => return,
                Restore::Nothing => &[][..],
                Restore::Formats(formats) => &formats[..],
            };
            let Some(open) = self.open() else { return };
            if open.empty().is_err() {
                return;
            }
            for (format, bytes) in formats {
                let _ = open.set(*format, bytes);
            }
        }
    }

    impl Drop for Board {
        fn drop(&mut self) {
            // SAFETY : notre fenêtre, créée sur ce fil.
            unsafe { DestroyWindow(self.hwnd) };
        }
    }

    /// Le presse-papiers ouvert ; fermé au `Drop`.
    pub(crate) struct Open;

    impl Open {
        pub(crate) fn empty(&self) -> Result<(), String> {
            // SAFETY : le presse-papiers est ouvert par nous.
            if unsafe { EmptyClipboard() } != 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error().to_string())
            }
        }

        /// Les marques de Windows qui tiennent le contenu posé hors de
        /// l'historique et du nuage : « ne pas surveiller », « pas dans
        /// l'historique », « pas dans le nuage » (un DWORD à 0) ; avec
        /// `own`, la marque de Dysflow (`own_mark`), qui les dit siennes
        /// (jamais sur un secret remis : il resterait lu comme le nôtre).
        pub(crate) fn mark_transient(&self, own: bool) {
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadToCloudClipboard"),
            ] {
                // SAFETY : un nom terminé par un NUL.
                let format = unsafe { RegisterClipboardFormatW(name) };
                if format != 0 {
                    let _ = self.set(format, &0u32.to_le_bytes());
                }
            }
            let mark = own_mark();
            if own && mark != 0 {
                let _ = self.set(mark, &[0]);
            }
        }

        /// Pose un format : ses octets dans une mémoire que le
        /// presse-papiers prend.
        pub(crate) fn set(&self, format: u32, bytes: &[u8]) -> Result<(), String> {
            // SAFETY : une mémoire neuve, remplie sous verrou ; donnée au
            // presse-papiers, ou libérée si elle est refusée.
            unsafe {
                let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
                if memory.is_null() {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                let target = GlobalLock(memory).cast::<u8>();
                if target.is_null() {
                    GlobalFree(memory);
                    return Err(std::io::Error::last_os_error().to_string());
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
                GlobalUnlock(memory);
                if SetClipboardData(format, memory as HANDLE).is_null() {
                    let why = std::io::Error::last_os_error().to_string();
                    GlobalFree(memory);
                    return Err(why);
                }
            }
            Ok(())
        }

        /// L'ancien contenu : chaque format à mémoire, lu en entier.
        pub(crate) fn save(&self) -> Restore {
            let mut offered = Vec::new();
            let mut format = 0;
            loop {
                // SAFETY : le presse-papiers est ouvert par nous.
                format = unsafe { EnumClipboardFormats(format) };
                if format == 0 {
                    break;
                }
                offered.push(format);
            }
            let read = formats_to_save(&offered)
                .into_iter()
                .map(|f| (f, self.read(f)))
                .collect();
            what_to_restore(&offered, read)
        }

        pub(crate) fn read(&self, format: u32) -> Option<Vec<u8>> {
            // SAFETY : la mémoire appartient au presse-papiers, ouvert par
            // nous ; lue sous verrou, sur sa taille, puis rendue.
            unsafe {
                let memory = GetClipboardData(format);
                if memory.is_null() {
                    return None;
                }
                let size = GlobalSize(memory);
                if size > SAVE_LIMIT {
                    return None;
                }
                let source = GlobalLock(memory).cast::<u8>();
                if source.is_null() {
                    return None;
                }
                let bytes = std::slice::from_raw_parts(source, size).to_vec();
                GlobalUnlock(memory);
                Some(bytes)
            }
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY : ouvert par nous.
            unsafe { CloseClipboard() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_v_is_four_steps_and_leaves_no_key_down() {
        assert_eq!(
            paste_keys(false),
            vec![
                (VK_CONTROL, true),
                (VK_V, true),
                (VK_V, false),
                (VK_CONTROL, false)
            ]
        );
    }

    #[test]
    fn a_ctrl_already_held_is_neither_pressed_nor_released() {
        assert_eq!(paste_keys(true), vec![(VK_V, true), (VK_V, false)]);
    }

    #[test]
    fn shift_alt_and_windows_spoil_the_paste_but_ctrl_does_not() {
        assert!(!spoiler_held(|_| false));
        assert!(!spoiler_held(|vk| vk == VK_CONTROL));
        for vk in [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN] {
            assert!(spoiler_held(|k| k == vk), "{vk:#x}");
        }
    }

    #[test]
    fn handle_formats_and_synthesized_text_are_not_saved() {
        let offered = [
            CF_UNICODETEXT,
            CF_TEXT,
            CF_OEMTEXT,
            16, // CF_LOCALE
            CF_BITMAP,
            8, // CF_DIB
            CF_ENHMETAFILE,
            CF_METAFILEPICT,
            CF_PALETTE,
            CF_OWNERDISPLAY,
            0x301,
            0xC0A5, // un format enregistré (HTML Format…)
        ];
        assert_eq!(
            formats_to_save(&offered),
            vec![CF_UNICODETEXT, 16, 8, 0xC0A5]
        );
        // Sans Unicode, le texte ANSI est le contenu : il est gardé.
        assert_eq!(
            formats_to_save(&[CF_TEXT, CF_OEMTEXT]),
            vec![CF_TEXT, CF_OEMTEXT]
        );
    }

    #[test]
    fn the_restore_keeps_what_was_read_whole() {
        assert_eq!(what_to_restore(&[], vec![]), Restore::Nothing);
        assert_eq!(
            what_to_restore(
                &[CF_UNICODETEXT, 8],
                vec![(CF_UNICODETEXT, Some(vec![1, 0])), (8, None)]
            ),
            Restore::Formats(vec![(CF_UNICODETEXT, vec![1, 0])])
        );
        // Rien de lisible (un métafichier seul) : le texte dicté reste.
        assert_eq!(what_to_restore(&[CF_ENHMETAFILE], vec![]), Restore::Leave);
        assert_eq!(
            what_to_restore(&[CF_UNICODETEXT], vec![(CF_UNICODETEXT, None)]),
            Restore::Leave
        );
    }

    #[test]
    fn the_restore_stays_under_its_limit() {
        let big = vec![0u8; SAVE_LIMIT];
        assert_eq!(
            what_to_restore(
                &[8, CF_UNICODETEXT],
                vec![(8, Some(big.clone())), (CF_UNICODETEXT, Some(vec![1, 0]))]
            ),
            Restore::Formats(vec![(8, big)])
        );
    }

    #[test]
    fn unicode_text_ends_with_a_nul() {
        assert_eq!(utf16_nul("é"), vec![0xE9, 0]);
        assert_eq!(utf16_nul(""), vec![0]);
    }
}
