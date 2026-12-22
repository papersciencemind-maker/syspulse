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
  --new-instance       open a separate window even if SysPulse is already running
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
            "--new-instance" => {
                run_gui(true);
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
    run_gui(false);
}

fn run_gui(new_instance: bool) {
    let flags = if new_instance {
        gtk::gio::ApplicationFlags::NON_UNIQUE
    } else {
        gtk::gio::ApplicationFlags::empty()
    };
    let app = gtk::Application::builder()
        .application_id("io.github.syspulse.App")
        .flags(flags)
        .build();
    app.connect_activate(ui::main_window::build_ui);
    // The option was already consumed above; do not hand it to GTK.
    app.run_with_args::<&str>(&[]);
}
