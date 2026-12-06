//! Ce que la dictée demande au système, sans GPUI : le presse-papiers est-il
//! à portée sans clic dans l'app, et (Windows) la pilule qui ne s'active
//! jamais. À part de `window` pour se vérifier sous Windows et Linux depuis
//! le Mac (crate de contrôle).

/// Le presse-papiers s'écrit-il sans clic dans une fenêtre de l'app ? Oui
/// sous Windows et sous X11 ; pas sous Wayland (`WAYLAND_DISPLAY` non vide),
/// où le compositeur ne le donne qu'à la fenêtre qui a reçu un clic : le
/// texte attend alors dans la pilule, avec « Copier ». Ailleurs (le Mac),
/// non : sa dictée est celle de l'app Swift.
pub fn clipboard_reachable(os: &str, wayland_display: Option<&str>) -> bool {
    match os {
        "windows" => true,
        "linux" => wayland_display.is_none_or(str::is_empty),
        _ => false,
    }
}

/// `WS_EX_NOACTIVATE` : une fenêtre que le système n'active pas de lui-même
/// (barre des tâches, Alt+Tab).
pub const NO_ACTIVATE: isize = 0x0800_0000;
/// `WM_MOUSEACTIVATE`, `WM_NCDESTROY` et `MA_NOACTIVATE` de `WinUser.h`.
pub const WM_MOUSEACTIVATE: u32 = 0x0021;
pub const WM_NCDESTROY: u32 = 0x0082;
pub const MA_NOACTIVATE: isize = 3;

/// Le style étendu `ex_style`, que le système n'active plus.
pub fn without_activation(ex_style: isize) -> isize {
    ex_style | NO_ACTIVATE
}

/// La réponse de la pilule à un message, avant GPUI : un clic ne l'active
/// pas (`MA_NOACTIVATE`), et le clic lui-même arrive ensuite
/// (`WM_LBUTTONDOWN`) : seul `MA_NOACTIVATEANDEAT` le jetterait. Tout le
/// reste (`None`) va à GPUI.
pub fn pill_answer(message: u32) -> Option<isize> {
    (message == WM_MOUSEACTIVATE).then_some(MA_NOACTIVATE)
}

/// Une fenêtre de l'app, hors pilule, a-t-elle le clavier ? `gpui` : ce
/// qu'en dit GPUI (sa fenêtre active est ouverte et n'est pas la pilule) ;
/// `foreground_own` : la fenêtre au premier plan est-elle à ce processus
/// (Windows seulement, `None` ailleurs).
///
/// Sous Windows, GPUI répond par `GetActiveWindow`, la dernière fenêtre
/// active du fil de l'app, même quand une autre app est au premier plan :
/// une fois le lecteur ouvert, la dictée se croyait toujours chez elle et
/// copiait au lieu de coller. Seul le premier plan tranche, comme
/// `KeyboardFocus.isOwn` sur le Mac.
pub fn own_window_has_keyboard(gpui: bool, foreground_own: Option<bool>) -> bool {
    gpui && foreground_own.unwrap_or(true)
}

/// La fenêtre au premier plan est-elle à ce processus ? `None` hors de
/// Windows, et sous Windows quand aucune fenêtre n'est au premier plan
/// (GPUI seul décide alors).
pub fn foreground_is_own() -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        // SAFETY : lit la fenêtre au premier plan et son processus ; un
        // `hwnd` nul (aucune fenêtre) n'est pas interrogé.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            Some(pid == GetCurrentProcessId())
        }
    }
    #[cfg(not(windows))]
    None
}

/// Le numéro de la sous-classe de la pilule.
#[cfg(windows)]
const SUBCLASS: usize = 0x6479_7366; // « dysf »

/// La pilule de `hwnd` ne s'active jamais, même au clic sur « Copier » ou
/// la croix, et ne prend donc jamais le clavier.
///
/// GPUI ne pose que `WS_EX_TOOLWINDOW | WS_EX_TOPMOST` pour un `PopUp`, et
/// répond `MA_ACTIVATE` à tout `WM_MOUSEACTIVATE` (gpui-pre-windows,
/// `events.rs`) : `WS_EX_NOACTIVATE` seul n'y suffit pas. La fenêtre est
/// donc sous-classée (`SetWindowSubclass`) : `WM_MOUSEACTIVATE` reçoit
/// `MA_NOACTIVATE` avant GPUI, tout le reste passe par `DefSubclassProc`
/// jusqu'à lui, et la sous-classe se retire à `WM_NCDESTROY`.
#[cfg(windows)]
pub fn forbid_activation(hwnd: isize) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::SetWindowSubclass;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE,
    };
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    // SAFETY : `hwnd` est la fenêtre de la pilule, vivante (elle vient de
    // s'ouvrir), lue, écrite et sous-classée sur le fil qui l'a créée ;
    // `subclass` est une fonction `extern "system"` de la bonne signature.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, without_activation(style));
        if SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}

/// La pilule sans le cadre que Windows 11 dessine autour de toute fenêtre
/// de ce genre (une bordure d'un pixel, des coins et une ombre) : sur sa
/// fenêtre transparente, il traçait un rectangle autour de la carte
/// arrondie. Le rendu du cadre par DWM est coupé, la bordure sans couleur
/// et les coins droits ; un Windows plus ancien qui ignore l'un de ces
/// réglages le dit, sans plus.
#[cfg(windows)]
pub fn without_frame(hwnd: isize) -> Result<(), String> {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    };
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    let settings: [(u32, u32); 3] = [
        (DWMWA_NCRENDERING_POLICY as u32, DWMNCRP_DISABLED as u32),
        (DWMWA_BORDER_COLOR as u32, DWMWA_COLOR_NONE),
        (
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            DWMWCP_DONOTROUND as u32,
        ),
    ];
    let mut refused = Vec::new();
    for (attribute, value) in settings {
        // SAFETY : la fenêtre de la pilule, vivante ; `value` est un u32
        // dont l'adresse et la taille sont passées ensemble.
        let result = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute as _,
                (&value as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        if result != 0 {
            refused.push(format!("{attribute} : 0x{result:08X}"));
        }
    }
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused.join(", "))
    }
}

#[cfg(windows)]
unsafe extern "system" fn subclass(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    if let Some(answer) = pill_answer(message) {
        return answer;
    }
    if message == WM_NCDESTROY {
        // SAFETY : la fenêtre est encore valide pendant WM_NCDESTROY.
        unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS) };
    }
    // SAFETY : les arguments sont ceux que le système vient de passer.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_app_in_the_foreground_wins_over_a_stale_active_window() {
        // GPUI dit « le lecteur est actif », mais une autre app est au
        // premier plan (Windows) : la dictée colle chez elle.
        assert!(!own_window_has_keyboard(true, Some(false)));
        assert!(own_window_has_keyboard(true, Some(true)));
        // Aucune fenêtre de l'app active : jamais chez nous.
        assert!(!own_window_has_keyboard(false, Some(true)));
        assert!(!own_window_has_keyboard(false, None));
        // Hors de Windows, GPUI seul décide.
        assert!(own_window_has_keyboard(true, None));
    }

    #[test]
    fn a_click_never_activates_the_pill_but_still_reaches_it() {
        assert_eq!(pill_answer(WM_MOUSEACTIVATE), Some(MA_NOACTIVATE));
        // WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY : à GPUI.
        for message in [0x0201, 0x0202, 0x0200, WM_NCDESTROY] {
            assert_eq!(pill_answer(message), None);
        }
    }

    #[test]
    fn the_pill_keeps_its_styles_and_never_activates() {
        // WS_EX_TOOLWINDOW | WS_EX_TOPMOST, posés par GPUI.
        let popup = 0x0000_0080 | 0x0000_0008;
        assert_eq!(without_activation(popup), popup | NO_ACTIVATE);
        assert_eq!(
            without_activation(without_activation(popup)),
            popup | NO_ACTIVATE
        );
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging as w;
            assert_eq!(NO_ACTIVATE, w::WS_EX_NOACTIVATE as isize);
            assert_eq!(WM_MOUSEACTIVATE, w::WM_MOUSEACTIVATE);
            assert_eq!(WM_NCDESTROY, w::WM_NCDESTROY);
            assert_eq!(MA_NOACTIVATE, w::MA_NOACTIVATE as isize);
        }
    }
}
