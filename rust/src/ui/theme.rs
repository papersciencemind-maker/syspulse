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
