//! SysPulse (Rust + GTK3 + Cairo).

mod config;
mod core;
mod format;
mod models;
mod shortcut;
#[cfg(test)]
mod tests;
mod ui;

use gtk::prelude::*;

const USAGE: &str = "SysPulse — lightweight system monitor\n\n\
Usage: syspulse [OPTION]\n\
  --install-shortcut   bind Ctrl+Shift+Esc to SysPulse (Cinnamon, current user)\n\
  --remove-shortcut    remove that key binding\n\
  --version            print the version\n\
  --help               show this help";

fn main() {
    if let Some(arg) = std::env::args().nth(1) {
        let result = match arg.as_str() {
            "--version" | "-V" => {
                println!("syspulse {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return;
            }
            "--install-shortcut" => shortcut::install().map(|()| "Ctrl+Shift+Esc now opens SysPulse."),
            "--remove-shortcut" => shortcut::remove().map(|()| "Shortcut removed."),
            _ => Err(format!("Unknown option: {arg}\n\n{USAGE}")),
        };
        match result {
            Ok(msg) => println!("{msg}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let app = gtk::Application::builder()
        .application_id("io.github.syspulse.App")
        .build();
    app.connect_activate(ui::main_window::build_ui);
    app.run();
}
