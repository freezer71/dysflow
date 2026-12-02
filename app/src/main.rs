// Sous Windows, l'app de bureau livrée (release) s'ouvre sans fenêtre de
// console ; ses messages d'échec au démarrage passent par une boîte du
// système (`startup::system_alert`). En debug, la console reste : les
// journaux et les paniques s'y lisent.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;

use dysflow_app::{launch, startup};

fn main() {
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
