//! Adaptive GTK3 CSS styling matching Linux Mint light/dark themes.

use gtk::prelude::*;

const APP_CSS: &str = r#"
.perf-sidebar {
    background-color: transparent;
    padding: 6px;
}
.perf-sidebar row {
    border-radius: 8px;
    margin: 2px 4px;
    padding: 2px 4px;
    transition: background-color 120ms ease;
}
.perf-sidebar row:hover {
    background-color: alpha(@theme_fg_color, 0.06);
}
.perf-sidebar row:selected {
    background-color: alpha(#1d8cf8, 0.16);
    color: @theme_fg_color;
}
.perf-sidebar row:selected label {
    color: @theme_fg_color;
}
.stat-card {
    background-color: alpha(@theme_fg_color, 0.035);
    border: 1px solid alpha(@theme_fg_color, 0.08);
    border-radius: 8px;
    padding: 8px 12px;
}
.status-bar {
    padding: 4px 12px;
    font-size: 92%;
}
"#;

pub fn apply_theme() {
    let provider = gtk::CssProvider::new();
    let _ = provider.load_from_data(APP_CSS.as_bytes());
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Appearance chosen by the user: follow the system, or force light / dark for SysPulse only.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Auto,
    Light,
    Dark,
}

impl Mode {
    pub fn parse(s: &str) -> Self {
        match s {
            "light" => Mode::Light,
            "dark" => Mode::Dark,
            _ => Mode::Auto,
        }
    }
}

/// Names of the GTK theme that could be the dark / light twin of `name`, best guess first.
pub fn variant_candidates(name: &str, dark: bool) -> Vec<String> {
    let lower = name.to_lowercase();
    let mut out = Vec::new();
    if dark {
        if lower.contains("light") {
            out.push(name.replace("Light", "Dark").replace("light", "dark"));
        }
        if !lower.contains("dark") {
            out.push(format!("{name}-Dark"));
            out.push(format!("{name}-dark"));
        }
    } else if lower.contains("dark") {
        out.push(name.replace("Dark", "Light").replace("dark", "light"));
        for cut in ["-Dark", "-dark", "_Dark", "_dark"] {
            if name.contains(cut) {
                out.push(name.replacen(cut, "", 1));
            }
        }
    }
    out.dedup();
    out
}

fn theme_exists(name: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    [
        format!("/usr/share/themes/{name}/gtk-3.0"),
        format!("{home}/.themes/{name}/gtk-3.0"),
        format!("{home}/.local/share/themes/{name}/gtk-3.0"),
    ]
    .iter()
    .any(|p| std::path::Path::new(p).is_dir())
}

thread_local! {
    static ORIGINAL: std::cell::RefCell<Option<(String, bool)>> = const { std::cell::RefCell::new(None) };
}

/// Apply `mode` to this application's GTK settings. The system theme is never changed.
pub fn apply_mode(mode: Mode) {
    let Some(settings) = gtk::Settings::default() else { return };
    let (orig_name, orig_dark) = ORIGINAL.with(|o| {
        o.borrow_mut()
            .get_or_insert_with(|| {
                (
                    settings.gtk_theme_name().map(|s| s.to_string()).unwrap_or_default(),
                    settings.is_gtk_application_prefer_dark_theme(),
                )
            })
            .clone()
    });
    match mode {
        Mode::Auto => {
            settings.set_gtk_theme_name(Some(&orig_name));
            settings.set_gtk_application_prefer_dark_theme(orig_dark);
        }
        Mode::Light | Mode::Dark => {
            let dark = mode == Mode::Dark;
            let twin = variant_candidates(&orig_name, dark)
                .into_iter()
                .find(|c| theme_exists(c));
            settings.set_gtk_theme_name(Some(twin.as_deref().unwrap_or(&orig_name)));
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
    }
}
