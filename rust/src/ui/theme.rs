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
/* Buttons shaped like MacMint Settings': soft rounded ones, red for actions that end something. */
button.sp-btn {
    border-radius: 8px;
    padding: 5px 14px;
}
button.sp-seg {
    padding: 4px 11px;
}
button.sp-btn.destructive-action {
    background: #ff453a;
    background-image: none;
    border: none;
    box-shadow: none;
    text-shadow: none;
    color: #ffffff;
}
button.sp-btn.destructive-action label {
    color: #ffffff;
}
button.sp-btn.destructive-action:hover {
    background: shade(#ff453a, 1.08);
}
button.sp-btn.destructive-action:active {
    background: shade(#ff453a, 0.88);
}
button.sp-btn.destructive-action:disabled {
    opacity: 0.45;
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
    if let Some(rest) = name.strip_prefix("MacMint-") {
        return macmint_candidates(rest, dark);
    }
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
    } else if lower.contains("dark") || lower.contains("black") {
        out.push(name.replace("Dark", "Light").replace("dark", "light"));
        for cut in ["-Darker", "-Dark", "-dark", "_Dark", "_dark"] {
            if name.contains(cut) {
                out.push(name.replacen(cut, "", 1));
            }
        }
        out.retain(|c| c != name);
        // A dark theme with no light twin would stay dark: use a stock light one.
        out.extend(["Mint-Y".to_string(), "Adwaita".to_string()]);
    }
    out.dedup();
    out
}

/// MacMint names its themes "MacMint-<Dark|Light|Black|Matte>[-accent]". Black and Matte are dark
/// too, and an accent's twin is only built once MacMint has applied it, so fall back to WhiteSur.
fn macmint_candidates(rest: &str, dark: bool) -> Vec<String> {
    let (kind, accent) = match rest.split_once('-') {
        Some((k, a)) => (k, format!("-{a}")),
        None => (rest, String::new()),
    };
    if dark == (kind != "Light") {
        return Vec::new(); // already the wanted kind
    }
    let want = if dark { "Dark" } else { "Light" };
    let mut out = vec![format!("MacMint-{want}{accent}"), format!("WhiteSur-{want}-solid")];
    out.push(if dark { "Mint-Y-Dark" } else { "Mint-Y" }.to_string());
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
    /// (GTK theme name, prefer-dark) GTK reported before SysPulse touched anything.
    static ORIGINAL: std::cell::RefCell<Option<(String, bool)>> = const { std::cell::RefCell::new(None) };
    static MODE: std::cell::Cell<Mode> = const { std::cell::Cell::new(Mode::Auto) };
    static WATCH: std::cell::RefCell<Option<gtk::gio::Settings>> = const { std::cell::RefCell::new(None) };
}

const IFACE_SCHEMA: &str = "org.cinnamon.desktop.interface";

fn iface_settings() -> Option<gtk::gio::Settings> {
    let src = gtk::gio::SettingsSchemaSource::default()?;
    src.lookup(IFACE_SCHEMA, true)?;
    Some(gtk::gio::Settings::new(IFACE_SCHEMA))
}

/// The theme the desktop is using right now. Read from the desktop settings (so a theme change
/// made while SysPulse is open is seen); GTK's own value is only the fallback because SysPulse
/// itself overwrites it.
fn system_theme(settings: &gtk::Settings) -> (String, bool) {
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
    match iface_settings().map(|g| g.string("gtk-theme").to_string()) {
        Some(n) if !n.is_empty() => (n, orig_dark),
        _ => (orig_name, orig_dark),
    }
}

/// Apply `mode` to this application's GTK settings. The system theme is never changed.
pub fn apply_mode(mode: Mode) {
    let Some(settings) = gtk::Settings::default() else { return };
    MODE.with(|m| m.set(mode));
    let (base, base_dark) = system_theme(&settings);
    match mode {
        Mode::Auto => {
            settings.set_gtk_theme_name(Some(&base));
            settings.set_gtk_application_prefer_dark_theme(base_dark);
        }
        Mode::Light | Mode::Dark => {
            let dark = mode == Mode::Dark;
            let twin = variant_candidates(&base, dark)
                .into_iter()
                .find(|c| theme_exists(c));
            settings.set_gtk_theme_name(Some(twin.as_deref().unwrap_or(&base)));
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
    }
}

/// Re-apply the chosen mode whenever the desktop theme changes (for example MacMint switching
/// between Light and Dark), so "Auto" really follows the system and Light/Dark follow its twin.
pub fn watch_system_theme() {
    let Some(g) = iface_settings() else { return };
    g.connect_changed(Some("gtk-theme"), |_, _| apply_mode(MODE.with(|m| m.get())));
    WATCH.with(|w| *w.borrow_mut() = Some(g));
}
