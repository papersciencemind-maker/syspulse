//! Main GTK3 window hosting all 5 tabs with lazy updates & keyboard shortcuts.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use crate::config::AppConfig;
use crate::core::collector::start_collector;
use crate::format::format_uptime;
use crate::models::SystemSnapshot;
use crate::ui::details_tab::DetailsTab;
use crate::ui::performance_tab::PerformanceTab;
use crate::ui::processes_tab::ProcessesTab;
use crate::ui::segmented::Segmented;
use crate::ui::services_tab::ServicesTab;
use crate::ui::startup_tab::StartupTab;
use crate::ui::theme::{apply_mode, apply_theme, watch_system_theme, Mode};

/// "500" -> "0.5s", "2000" -> "2s".
fn rate_label(ms: &str) -> String {
    format!("{}s", ms.parse::<f64>().unwrap_or(1000.0) / 1000.0)
}

/// MacMint's menu bar applet shows close / minimize / maximize for a maximized window.
fn menu_bar_has_window_buttons() -> bool {
    let Some(src) = gtk::gio::SettingsSchemaSource::default() else { return false };
    if src.lookup("org.cinnamon", true).is_none() {
        return false;
    }
    gtk::gio::Settings::new("org.cinnamon")
        .strv("enabled-applets")
        .iter()
        .any(|a| a.contains(":macmint-menubar@macmint:"))
}

pub fn build_ui(app: &gtk::Application) {
    // A second launch (for example from the keyboard shortcut) raises the open window.
    // If it sits on another workspace it comes here, rather than taking you there.
    if let Some(existing) = app.windows().first() {
        existing.stick();
        existing.unstick();
        existing.present();
        return;
    }
    apply_theme();
    let cfg = AppConfig::load();
    apply_mode(Mode::parse(&cfg.theme));
    watch_system_theme();

    let win = gtk::ApplicationWindow::new(app);
    win.set_title("SysPulse");
    win.set_size_request(760, 480);
    win.set_default_size(cfg.window_width, cfg.window_height);
    if cfg.window_maximized {
        win.maximize();
    }
    win.set_icon_name(Some("syspulse"));
    if gtk::IconTheme::default().is_some_and(|t| !t.has_icon("syspulse")) {
        win.set_icon_name(Some("utilities-system-monitor"));
    }

    let header = gtk::HeaderBar::new();
    header.set_show_close_button(true);
    header.set_title(Some("SysPulse"));
    header.set_subtitle(Some(concat!("v", env!("CARGO_PKG_VERSION"))));

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(140);

    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&stack));
    header.set_custom_title(Some(&switcher));

    let pause_btn = gtk::ToggleButton::new();
    pause_btn.set_tooltip_text(Some("Pause / Resume updates"));
    let pause_icon = gtk::Image::from_icon_name(Some("media-playback-pause-symbolic"), gtk::IconSize::Button);
    pause_btn.add(&pause_icon);
    header.pack_end(&pause_btn);

    // A button showing the current interval; its choices open in a popover.
    let rate = Segmented::new(
        &[("500", "0.5s"), ("1000", "1s"), ("2000", "2s"), ("5000", "5s")],
        &cfg.refresh_ms.to_string(),
    );
    let rate_btn = gtk::MenuButton::new();
    rate_btn.set_label(&rate_label(&rate.active()));
    let rate_pop = gtk::Popover::new(Some(&rate_btn));
    rate.widget.set_margin(8);
    rate.widget.show_all();
    rate_pop.add(&rate.widget);
    rate_btn.set_popover(Some(&rate_pop));
    header.pack_end(&rate_btn);

    let theme = Segmented::new(&[("auto", "Auto"), ("light", "Light"), ("dark", "Dark")], &cfg.theme);
    theme.widget.set_tooltip_text(Some("Appearance: follow system, light or dark"));
    theme.widget.style_context().add_class("stack-switcher"); // framed like the tabs
    theme.widget.set_margin_start(8);
    theme.connect_changed(|id| apply_mode(Mode::parse(id)));
    header.pack_end(&theme.widget);
    win.set_titlebar(Some(&header));
    // Maximized under MacMint: the menu bar already has the window buttons, so do not repeat them.
    {
        let header = header.clone();
        win.connect_window_state_event(move |_, ev| {
            let maximized = ev.new_window_state().contains(gdk::WindowState::MAXIMIZED);
            header.set_show_close_button(!(maximized && menu_bar_has_window_buttons()));
            glib::Propagation::Proceed
        });
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let proc_tab = ProcessesTab::new(cfg.group_by_app);
    let perf_tab = PerformanceTab::new(cfg.show_per_core, cfg.perf_paned_pos);
    let startup_tab = StartupTab::new();
    let services_tab = ServicesTab::new();
    let details_tab = DetailsTab::new();

    proc_tab.set_sort_state(&cfg.proc_sort);
    details_tab.set_sort_state(&cfg.details_sort);
    stack.add_titled(&proc_tab.widget, "processes", "Processes");
    stack.add_titled(&perf_tab.widget, "performance", "Performance");
    stack.add_titled(&startup_tab.widget, "startup", "Startup");
    stack.add_titled(&services_tab.widget, "services", "Services");
    stack.add_titled(&details_tab.widget, "details", "Details");
    let last_tab = cfg.last_tab.clone();
    stack.set_visible_child_name(&last_tab);
    root.pack_start(&stack, true, true, 0);

    root.pack_start(&gtk::Separator::new(gtk::Orientation::Horizontal), false, false, 0);
    let sbar = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    sbar.style_context().add_class("status-bar");
    let s_cpu = gtk::Label::new(Some("CPU: —"));
    let s_mem = gtk::Label::new(Some("Memory: —"));
    let s_gpu = gtk::Label::new(Some(""));
    let s_bat = gtk::Label::new(Some(""));
    let s_procs = gtk::Label::new(Some("Processes: —"));
    let s_up = gtk::Label::new(Some("Up time: —"));
    s_cpu.set_xalign(0.0);
    s_mem.set_xalign(0.0);
    s_gpu.set_xalign(0.0);
    s_gpu.set_ellipsize(gtk::pango::EllipsizeMode::End);
    s_bat.set_xalign(0.0);
    s_procs.set_xalign(0.0);
    s_up.set_xalign(1.0);
    sbar.pack_start(&s_cpu, false, false, 0);
    sbar.pack_start(&s_mem, false, false, 0);
    sbar.pack_start(&s_gpu, true, true, 0);
    sbar.pack_start(&s_bat, false, false, 0);
    sbar.pack_start(&s_procs, false, false, 0);
    sbar.pack_end(&s_up, false, false, 0);
    root.pack_start(&sbar, false, false, 0);

    win.add(&root);

    let last_snap: Rc<RefCell<Option<SystemSnapshot>>> = Rc::new(RefCell::new(None));
    #[allow(deprecated)]
    let (tx, rx) = glib::MainContext::channel::<SystemSnapshot>(glib::Priority::DEFAULT);

    let handle = Rc::new(start_collector(cfg.refresh_ms, move |snap| {
        let _ = tx.send(snap);
    }));
    handle.set_need_process_extras(matches!(cfg.last_tab.as_str(), "processes" | "details"));

    // Lazy update: only redraw currently visible tab!
    let update_visible = {
        let stack = stack.clone();
        let proc_tab = Rc::clone(&proc_tab);
        let perf_tab = Rc::clone(&perf_tab);
        let details_tab = Rc::clone(&details_tab);
        Rc::new(move |snap: &SystemSnapshot| {
            match stack.visible_child_name().as_deref() {
                Some("performance") => perf_tab.update_snapshot(snap),
                Some("details") => details_tab.update_snapshot(snap),
                Some("startup") | Some("services") => {}
                _ => proc_tab.update_snapshot(snap),
            }
        })
    };

    {
        let last_snap = Rc::clone(&last_snap);
        let update_visible = Rc::clone(&update_visible);
        let s_cpu = s_cpu.clone();
        let s_mem = s_mem.clone();
        let s_gpu = s_gpu.clone();
        let s_bat = s_bat.clone();
        let s_procs = s_procs.clone();
        let s_up = s_up.clone();
        rx.attach(None, move |snap| {
            update_visible(&snap);
            let temp_sfx = snap
                .sensors
                .cpu_temp_c
                .map(|t| format!(" ({t:.0}°C)"))
                .unwrap_or_default();
            s_cpu.set_text(&format!("CPU: {:.0}%{temp_sfx}", snap.cpu.total_percent));
            s_mem.set_text(&format!("Memory: {:.0}%", snap.memory.percent));
            let gpu_parts: Vec<String> = snap
                .gpus
                .iter()
                .filter_map(|g| {
                    g.utilization_percent.map(|u| {
                        let p = if g.util_is_estimated { "~" } else { "" };
                        format!("{}: {p}{u:.0}%", g.short_name)
                    })
                })
                .collect();
            s_gpu.set_text(&gpu_parts.join("  |  "));
            if let Some(pct) = snap.sensors.battery_percent {
                if snap.sensors.battery_status.is_empty() {
                    s_bat.set_text(&format!("Battery: {pct}%"));
                } else {
                    s_bat.set_text(&format!("Battery: {pct}% ({})", snap.sensors.battery_status));
                }
            } else {
                s_bat.set_text("");
            }
            s_procs.set_text(&format!("Processes: {}", snap.cpu.total_processes));
            s_up.set_text(&format!("Up time: {}", format_uptime(snap.cpu.uptime_seconds)));
            *last_snap.borrow_mut() = Some(snap);
            glib::ControlFlow::Continue
        });
    }

    {
        let h = Rc::clone(&handle);
        let last_snap = Rc::clone(&last_snap);
        let update_visible = Rc::clone(&update_visible);
        stack.connect_visible_child_name_notify(move |st| {
            let name = st.visible_child_name();
            let need = matches!(name.as_deref(), Some("processes") | Some("details"));
            h.set_need_process_extras(need);
            if let Some(ref s) = *last_snap.borrow() {
                update_visible(s);
            }
        });
    }

    {
        let h = Rc::clone(&handle);
        let icon = pause_icon.clone();
        pause_btn.connect_toggled(move |btn| {
            let paused = btn.is_active();
            h.set_paused(paused);
            icon.set_from_icon_name(
                Some(if paused {
                    "media-playback-start-symbolic"
                } else {
                    "media-playback-pause-symbolic"
                }),
                gtk::IconSize::Button,
            );
        });
    }

    {
        let h = Rc::clone(&handle);
        let btn = rate_btn.clone();
        let pop = rate_pop.clone();
        rate.connect_changed(move |id| {
            if let Ok(ms) = id.parse::<u64>() {
                h.set_interval_ms(ms);
                btn.set_label(&rate_label(id));
                pop.popdown();
            }
        });
    }

    {
        let stack = stack.clone();
        let proc_tab = Rc::clone(&proc_tab);
        win.connect_key_press_event(move |w, ev| {
            let ctrl = ev.state().contains(gdk::ModifierType::CONTROL_MASK);
            let key = ev.keyval();
            if ctrl && (key == gdk::keys::constants::f || key == gdk::keys::constants::F) {
                stack.set_visible_child_name("processes");
                proc_tab.focus_search();
                return glib::Propagation::Stop;
            }
            if ctrl && (key == gdk::keys::constants::q || key == gdk::keys::constants::Q) {
                w.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    {
        let h = Rc::clone(&handle);
        let stack_s = stack.clone();
        let rate_s = rate.clone();
        let theme_s = theme.clone();
        let proc_s = Rc::clone(&proc_tab);
        let details_s = Rc::clone(&details_tab);
        let perf_s = Rc::clone(&perf_tab);
        win.connect_delete_event(move |w, _| {
            let maximized = w.is_maximized();
            let (width, height) = if maximized {
                (cfg.window_width, cfg.window_height)
            } else {
                w.size()
            };
            let refresh_ms = rate_s.active().parse::<u64>().unwrap_or(1000);
            AppConfig {
                window_width: width,
                window_height: height,
                window_maximized: maximized,
                perf_paned_pos: perf_s.get_paned_position(),
                refresh_ms,
                last_tab: stack_s
                    .visible_child_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "processes".into()),
                group_by_app: proc_s.is_group_by_app(),
                show_per_core: perf_s.is_per_core_active(),
                proc_sort: proc_s.sort_state(),
                details_sort: details_s.sort_state(),
                theme: theme_s.active(),
            }
            .save();
            h.stop();
            glib::Propagation::Proceed
        });
    }

    win.show_all();
    // A Stack ignores set_visible_child_name for pages that are not yet shown, so restore the tab now.
    stack.set_visible_child_name(&last_tab);
}
