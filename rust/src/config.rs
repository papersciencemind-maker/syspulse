//! Lightweight user configuration stored in ~/.config/syspulse/config.ini (zero dependencies).

use std::fs;
use std::path::PathBuf;

use crate::ui::performance_tab::SIDEBAR_MIN;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub window_width: i32,
    pub window_height: i32,
    pub window_maximized: bool,
    pub perf_paned_pos: i32,
    pub refresh_ms: u64,
    pub last_tab: String,
    pub group_by_app: bool,
    pub show_per_core: bool,
    /// Sort of the Processes / Details tables as "column:asc|desc" (GTK model column index).
    pub proc_sort: String,
    pub details_sort: String,
    /// "auto" (follow the system), "light" or "dark".
    pub theme: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            window_width: 1120,
            window_height: 700,
            window_maximized: false,
            perf_paned_pos: SIDEBAR_MIN,
            refresh_ms: 1000,
            last_tab: "processes".into(),
            group_by_app: true,
            show_per_core: true,
            proc_sort: "5:desc".into(),
            details_sort: "0:asc".into(),
            theme: "auto".into(),
        }
    }
}

fn config_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join(".config/syspulse/config.ini")
}

impl AppConfig {
    pub fn load() -> Self {
        match fs::read_to_string(config_path()) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim();
            let val = v.trim();
            match key {
                "window_width" => {
                    if let Ok(n) = val.parse::<i32>() {
                        cfg.window_width = n.max(760);
                    }
                }
                "window_height" => {
                    if let Ok(n) = val.parse::<i32>() {
                        cfg.window_height = n.max(480);
                    }
                }
                "window_maximized" => cfg.window_maximized = val == "true",
                "perf_paned_pos" => {
                    if let Ok(n) = val.parse::<i32>() {
                        cfg.perf_paned_pos = n.clamp(SIDEBAR_MIN, 460);
                    }
                }
                "refresh_ms" => {
                    if let Ok(n) = val.parse::<u64>() {
                        if [500, 1000, 2000, 5000].contains(&n) {
                            cfg.refresh_ms = n;
                        }
                    }
                }
                "last_tab" => {
                    if ["processes", "performance", "startup", "services", "details"].contains(&val) {
                        cfg.last_tab = val.to_string();
                    }
                }
                "group_by_app" => cfg.group_by_app = val != "false",
                "show_per_core" => cfg.show_per_core = val != "false",
                "proc_sort" if valid_sort(val) => cfg.proc_sort = val.to_string(),
                "details_sort" if valid_sort(val) => cfg.details_sort = val.to_string(),
                "theme" if ["auto", "light", "dark"].contains(&val) => cfg.theme = val.to_string(),
                _ => {}
            }
        }
        cfg
    }

    pub fn render(&self) -> String {
        format!(
            "window_width={}\nwindow_height={}\nwindow_maximized={}\nperf_paned_pos={}\nrefresh_ms={}\nlast_tab={}\ngroup_by_app={}\nshow_per_core={}\nproc_sort={}\ndetails_sort={}\ntheme={}\n",
            self.window_width.max(760),
            self.window_height.max(480),
            self.window_maximized,
            self.perf_paned_pos.clamp(SIDEBAR_MIN, 460),
            self.refresh_ms,
            self.last_tab,
            self.group_by_app,
            self.show_per_core,
            self.proc_sort,
            self.details_sort,
            self.theme
        )
    }

    pub fn save(&self) {
        let p = config_path();
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(p, self.render());
    }
}

/// "<column>:<asc|desc>" with a small non-negative column index.
pub fn valid_sort(v: &str) -> bool {
    match v.split_once(':') {
        Some((c, d)) => c.parse::<u32>().is_ok_and(|n| n < 64) && (d == "asc" || d == "desc"),
        None => false,
    }
}

/// Parse a stored sort string into (column, descending).
pub fn parse_sort(v: &str) -> Option<(u32, bool)> {
    if !valid_sort(v) {
        return None;
    }
    let (c, d) = v.split_once(':')?;
    Some((c.parse().ok()?, d == "desc"))
}
