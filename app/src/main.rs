// Sous Windows, l'app de bureau livrée (release) s'ouvre sans fenêtre de
// console ; ses messages d'échec au démarrage passent par une boîte du
// système (`startup::system_alert`). En debug, la console reste : les
// journaux et les paniques s'y lisent.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;

use dysflow_app::{launch, startup};

fn main() {
    // install.sh, après la copie : l'entrée du bureau et l'icône, pour que
    // les lanceurs voient l'app avant son premier lancement. Ni fenêtre ni
    // instance.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--entree-bureau")) {
        dysflow_app::hotkey::entry::install_for_user();
        return;
    }
    match launch::parse(std::env::args_os().skip(1)) {
        Ok(launch) => dysflow_app::run(launch),
        // Des arguments refusés : le message, puis le code 2 (l'usage).
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "{message}");
            startup::system_alert(&message);
            std::process::exit(2)
        }
    }
}
