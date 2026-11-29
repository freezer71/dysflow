//! La saisie de la dictée sous Wayland (Hyprland, wlroots). Les règles pures
//! (`rules`) compilent et s'essaient partout ; le vrai moyen de saisie est
//! sous `cfg(target_os = "linux")` : le presse-papiers par data-control
//! (`clipboard`), puis le clavier virtuel et le `Deliverer` (tâche 4).

#[cfg(target_os = "linux")]
pub mod clipboard;
pub mod rules;
