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

/// `WS_EX_NOACTIVATE` : une fenêtre qu'un clic n'active pas (le clavier
/// reste à l'app où l'on écrit).
pub const NO_ACTIVATE: isize = 0x0800_0000;

/// Le style étendu `ex_style`, qu'un clic n'active plus.
pub fn without_activation(ex_style: isize) -> isize {
    ex_style | NO_ACTIVATE
}

/// Ajoute `WS_EX_NOACTIVATE` au style étendu de `hwnd` : GPUI ne pose que
/// `WS_EX_TOOLWINDOW | WS_EX_TOPMOST` pour une fenêtre `PopUp`, et un clic
/// sur « Copier » ou la croix prendrait sinon le clavier.
#[cfg(windows)]
pub fn forbid_activation(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE,
    };
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    // SAFETY : `hwnd` est la fenêtre de la pilule, vivante (elle vient de
    // s'ouvrir), lue et écrite sur le fil qui l'a créée.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, without_activation(style));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            NO_ACTIVATE,
            windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOACTIVATE as isize
        );
    }
}
