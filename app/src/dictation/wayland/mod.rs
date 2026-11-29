//! La saisie de la dictée sous Wayland (Hyprland, wlroots). Les règles pures
//! (`rules`) compilent et s'essaient partout ; le vrai moyen de saisie vient
//! avec les tâches suivantes, sous `cfg(target_os = "linux")`.

pub mod rules;
