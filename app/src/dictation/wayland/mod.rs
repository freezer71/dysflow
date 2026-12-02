//! La saisie de la dictée sous Wayland (Hyprland, wlroots). Les règles pures
//! (`rules`) compilent et s'essaient partout ; le vrai moyen de saisie est
//! sous `cfg(target_os = "linux")` : le presse-papiers par data-control
//! (`clipboard`) et le clavier virtuel (`keyboard`). Le `Deliverer`
//! (`deliverer`) les mène ; sa séquence s'essaie partout.

#[cfg(target_os = "linux")]
pub mod clipboard;
pub mod deliverer;
#[cfg(target_os = "linux")]
pub mod keyboard;
pub mod rules;
