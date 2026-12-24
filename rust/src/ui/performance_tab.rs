//! Performance tab: draggable Paned sidebar + scrollable Cairo charts for CPU, Memory, Disk, Network, Multi-GPU.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::prelude::*;

use crate::format::{format_bytes, format_rate, format_uptime};
use crate::models::{DiskInfo, GpuInfo, NetInterfaceInfo, SystemSnapshot};
use crate::ui::charts::{LineChart, MemoryBar};

const GPU_COLORS: [&str; 4] = ["#10b981", "#06b6d4", "#f59e0b", "#ec4899"];
/// Narrowest sidebar that still shows names such as "GPU 0 · Intel UHD" whole.
pub const SIDEBAR_MIN: i32 = 310;
const DISK_COLOR: &str = "#f59e0b";
const NET_RX_COLOR: &str = "#0ea5e9";
const NET_TX_COLOR: &str = "#f43f5e";

struct DiskWidgets {
    spark: LineChart,
    side_sub: gtk::Label,
    chart: LineChart,
    lbl_active: gtk::Label,
    lbl_read: gtk::Label,
    lbl_write: gtk::Label,
    lbl_size: gtk::Label,
    lbl_riops: gtk::Label,
    lbl_wiops: gtk::Label,
    lbl_temp: gtk::Label,
}

struct NetWidgets {
    spark: LineChart,
    side_sub: gtk::Label,
    rx_chart: LineChart,
    tx_chart: LineChart,
    state_lbl: gtk::Label,
    lbl_rx: gtk::Label,
    lbl_tx: gtk::Label,
    lbl_ip: gtk::Label,
    lbl_speed: gtk::Label,
    lbl_tot_rx: gtk::Label,
    lbl_tot_tx: gtk::Label,
    lbl_temp: Option<gtk::Label>,
}

struct GpuWidgets {
    spark: LineChart,
    side_sub: gtk::Label,
    chart: LineChart,
    vram_bar: Option<MemoryBar>,
    lbl_util: gtk::Label,
    lbl_vram: gtk::Label,
    lbl_temp: gtk::Label,
    lbl_power: gtk::Label,
    lbl_clock: gtk::Label,
    lbl_driver: gtk::Label,
    note_lbl: gtk::Label,
}

pub struct PerformanceTab {
    pub widget: gtk::Box,
    paned: gtk::Paned,
    sidebar: gtk::ListBox,
    detail_stack: gtk::Stack,
    row_pages: Rc<RefCell<Vec<String>>>,
    cpu_spark: LineChart,
    cpu_side_sub: gtk::Label,
    cpu_model_lbl: gtk::Label,
    cpu_main_chart: LineChart,
    cpu_chart_stack: gtk::Stack,
    core_grid: gtk::Grid,
    core_charts: RefCell<Vec<LineChart>>,
    per_core_check: gtk::CheckButton,
    lbl_cpu_util: gtk::Label,
    lbl_cpu_speed: gtk::Label,
    lbl_cpu_cores: gtk::Label,
    lbl_cpu_load: gtk::Label,
    lbl_cpu_procs: gtk::Label,
    lbl_cpu_threads: gtk::Label,
    lbl_cpu_uptime: gtk::Label,
    lbl_cpu_temp: gtk::Label,
    mem_spark: LineChart,
    mem_side_sub: gtk::Label,
    mem_total_lbl: gtk::Label,
    mem_main_chart: LineChart,
    mem_bar: MemoryBar,
    lbl_mem_used: gtk::Label,
    lbl_mem_avail: gtk::Label,
    lbl_mem_cached: gtk::Label,
    lbl_mem_buffers: gtk::Label,
    lbl_mem_swap: gtk::Label,
    disks: RefCell<HashMap<String, DiskWidgets>>,
    nets: RefCell<HashMap<String, NetWidgets>>,
    gpus: RefCell<HashMap<String, GpuWidgets>>,
}

fn wrap_page(w: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    sc.set_shadow_type(gtk::ShadowType::None);
    sc.add(w);
    sc
}

fn make_stat(grid: &gtk::Grid, col: i32, row: i32, title: &str, value: &str) -> gtk::Label {
    let cell = gtk::Box::new(gtk::Orientation::Vertical, 2);
    cell.style_context().add_class("stat-card");
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.style_context().add_class("dim-label");
    let v = gtk::Label::new(None);
    v.set_markup(&format!("<span size='large' weight='bold'>{value}</span>"));
    v.set_xalign(0.0);
    v.set_ellipsize(gtk::pango::EllipsizeMode::End);
    cell.pack_start(&t, false, false, 0);
    cell.pack_start(&v, false, false, 0);
    grid.attach(&cell, col, row, 1, 1);
    v
}

fn set_stat(lbl: &gtk::Label, value: &str) {
    lbl.set_markup(&format!("<span size='large' weight='bold'>{value}</span>"));
}

fn make_sidebar_row(title: &str, sub: &gtk::Label, spark: &LineChart) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.set_halign(gtk::Align::Fill);
    let box_h = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    box_h.set_border_width(6);
    box_h.set_hexpand(true);
    box_h.set_halign(gtk::Align::Fill);

    spark.widget.set_size_request(64, 36);
    spark.widget.set_hexpand(false);
    spark.widget.set_vexpand(false);
    spark.widget.set_valign(gtk::Align::Center);
    box_h.pack_start(&spark.widget, false, false, 0);

    let tb = gtk::Box::new(gtk::Orientation::Vertical, 2);
    tb.set_hexpand(true);
    tb.set_halign(gtk::Align::Fill);
    tb.set_valign(gtk::Align::Center);
    let tl = gtk::Label::new(None);
    tl.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(title)));
    tl.set_xalign(0.0);
    tl.set_ellipsize(gtk::pango::EllipsizeMode::End);
    tb.pack_start(&tl, false, false, 0);
    sub.set_xalign(0.0);
    sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    tb.pack_start(sub, false, false, 0);
    box_h.pack_start(&tb, true, true, 0);

    row.add(&box_h);
    row
}

fn friendly_net(iface: &str) -> String {
    if iface.starts_with("wl") || iface.starts_with("wlan") {
        format!("Wi-Fi ({iface})")
    } else if iface.starts_with("en") || iface.starts_with("eth") {
        format!("Ethernet ({iface})")
    } else {
        iface.to_string()
    }
}

fn normalize_rates(vals: &[f64]) -> Vec<f64> {
    let peak = vals.iter().copied().fold(0.0_f64, f64::max);
    let scale = (peak * 1.15).max(1024.0);
    vals.iter().map(|v| ((v / scale) * 100.0).min(100.0)).collect()
}

impl PerformanceTab {
    pub fn new(show_per_core: bool, paned_pos: i32) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_position(paned_pos.clamp(SIDEBAR_MIN, 460));
        root.pack_start(&paned, true, true, 0);

        let sidebar = gtk::ListBox::new();
        sidebar.set_selection_mode(gtk::SelectionMode::Browse);
        sidebar.style_context().add_class("perf-sidebar");
        let side_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        side_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        side_scroll.set_size_request(SIDEBAR_MIN, -1);
        side_scroll.add(&sidebar);
        paned.pack1(&side_scroll, false, false);

        let detail_stack = gtk::Stack::new();
        detail_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        detail_stack.set_transition_duration(120);
        detail_stack.set_hexpand(true);
        detail_stack.set_vexpand(true);
        paned.pack2(&detail_stack, true, false);

        let row_pages: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let stack = detail_stack.clone();
            let pages = Rc::clone(&row_pages);
            sidebar.connect_row_selected(move |_, row| {
                if let Some(r) = row {
                    let idx = r.index();
                    if idx >= 0 {
                        if let Some(name) = pages.borrow().get(idx as usize) {
                            stack.set_visible_child_name(name);
                        }
                    }
                }
            });
        }

        // CPU sidebar + page
        let cpu_spark = LineChart::new("#1d8cf8", "", false, 36, true, false);
        let cpu_side_sub = gtk::Label::new(Some("0%"));
        cpu_side_sub.style_context().add_class("dim-label");
        let cpu_row = make_sidebar_row("CPU", &cpu_side_sub, &cpu_spark);
        sidebar.add(&cpu_row);
        row_pages.borrow_mut().push("cpu".into());

        let cpu_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        cpu_page.set_border_width(14);
        let ch = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let ct = gtk::Label::new(None);
        ct.set_markup("<span size='x-large' weight='bold'>CPU</span>");
        ct.set_xalign(0.0);
        ch.pack_start(&ct, false, false, 0);
        let cpu_model_lbl = gtk::Label::new(Some(""));
        cpu_model_lbl.set_xalign(1.0);
        cpu_model_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        cpu_model_lbl.style_context().add_class("dim-label");
        ch.pack_end(&cpu_model_lbl, true, true, 0);
        cpu_page.pack_start(&ch, false, false, 0);

        let cmode = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let csub = gtk::Label::new(Some("% Utilization (60 seconds)"));
        csub.style_context().add_class("dim-label");
        cmode.pack_start(&csub, false, false, 0);
        let per_core_check = gtk::CheckButton::with_label("Show logical processors");
        per_core_check.set_active(show_per_core);
        cmode.pack_end(&per_core_check, false, false, 0);
        cpu_page.pack_start(&cmode, false, false, 0);

        let cpu_chart_stack = gtk::Stack::new();
        let cpu_main_chart = LineChart::new("#1d8cf8", "", true, 150, false, true);
        cpu_chart_stack.add_named(&cpu_main_chart.widget, "overall");

        let core_grid = gtk::Grid::new();
        core_grid.set_column_spacing(6);
        core_grid.set_row_spacing(6);
        core_grid.set_column_homogeneous(true);
        core_grid.set_row_homogeneous(true);
        let core_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        core_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        core_sc.add(&core_grid);
        cpu_chart_stack.add_named(&core_sc, "cores");
        cpu_page.pack_start(&cpu_chart_stack, true, true, 0);

        let cstats = gtk::Grid::new();
        cstats.set_column_spacing(10);
        cstats.set_row_spacing(10);
        cstats.set_column_homogeneous(true);
        let lbl_cpu_util = make_stat(&cstats, 0, 0, "Utilization", "0%");
        let lbl_cpu_speed = make_stat(&cstats, 1, 0, "Speed", "—");
        let lbl_cpu_cores = make_stat(&cstats, 2, 0, "Cores / Threads", "—");
        let lbl_cpu_load = make_stat(&cstats, 3, 0, "Load avg (1/5/15m)", "—");
        let lbl_cpu_procs = make_stat(&cstats, 0, 1, "Processes", "0");
        let lbl_cpu_threads = make_stat(&cstats, 1, 1, "Total Threads", "0");
        let lbl_cpu_uptime = make_stat(&cstats, 2, 1, "Up time", "00:00:00");
        let lbl_cpu_temp = make_stat(&cstats, 3, 1, "Temperature", "—");
        cpu_page.pack_start(&cstats, false, false, 0);
        detail_stack.add_named(&wrap_page(&cpu_page), "cpu");

        // Memory sidebar + page
        let mem_spark = LineChart::new("#8b5cf6", "", false, 36, true, false);
        let mem_side_sub = gtk::Label::new(Some("0 / 0 GB (0%)"));
        mem_side_sub.style_context().add_class("dim-label");
        let mem_row = make_sidebar_row("Memory", &mem_side_sub, &mem_spark);
        sidebar.add(&mem_row);
        row_pages.borrow_mut().push("memory".into());

        let mem_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        mem_page.set_border_width(14);
        let mh = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let mt = gtk::Label::new(None);
        mt.set_markup("<span size='x-large' weight='bold'>Memory</span>");
        mt.set_xalign(0.0);
        mh.pack_start(&mt, false, false, 0);
        let mem_total_lbl = gtk::Label::new(Some(""));
        mem_total_lbl.set_xalign(1.0);
        mem_total_lbl.style_context().add_class("dim-label");
        mh.pack_end(&mem_total_lbl, true, true, 0);
        mem_page.pack_start(&mh, false, false, 0);

        let msub = gtk::Label::new(Some("Memory usage (60 seconds)"));
        msub.set_xalign(0.0);
        msub.style_context().add_class("dim-label");
        mem_page.pack_start(&msub, false, false, 0);

        let mem_main_chart = LineChart::new("#8b5cf6", "", true, 150, false, true);
        mem_page.pack_start(&mem_main_chart.widget, true, true, 0);
        let mem_bar = MemoryBar::new("#8b5cf6");
        mem_page.pack_start(&mem_bar.widget, false, false, 0);

        let legend = gtk::Label::new(None);
        legend.set_markup("<span foreground='#8b5cf6'>■</span> In use   □ Available (includes cache)");
        legend.set_xalign(0.0);
        legend.style_context().add_class("dim-label");
        mem_page.pack_start(&legend, false, false, 0);

        let mstats = gtk::Grid::new();
        mstats.set_column_spacing(10);
        mstats.set_row_spacing(10);
        mstats.set_column_homogeneous(true);
        let lbl_mem_used = make_stat(&mstats, 0, 0, "In use", "0 B");
        let lbl_mem_avail = make_stat(&mstats, 1, 0, "Available", "0 B");
        let lbl_mem_cached = make_stat(&mstats, 2, 0, "Cached", "0 B");
        let lbl_mem_buffers = make_stat(&mstats, 0, 1, "Buffers", "0 B");
        let lbl_mem_swap = make_stat(&mstats, 1, 1, "Swap used", "0 / 0 B");
        mem_page.pack_start(&mstats, false, false, 0);
        detail_stack.add_named(&wrap_page(&mem_page), "memory");

        sidebar.select_row(Some(&cpu_row));

        let tab = Rc::new(Self {
            widget: root,
            paned,
            sidebar,
            detail_stack,
            row_pages,
            cpu_spark,
            cpu_side_sub,
            cpu_model_lbl,
            cpu_main_chart,
            cpu_chart_stack,
            core_grid,
            core_charts: RefCell::new(Vec::new()),
            per_core_check,
            lbl_cpu_util,
            lbl_cpu_speed,
            lbl_cpu_cores,
            lbl_cpu_load,
            lbl_cpu_procs,
            lbl_cpu_threads,
            lbl_cpu_uptime,
            lbl_cpu_temp,
            mem_spark,
            mem_side_sub,
            mem_total_lbl,
            mem_main_chart,
            mem_bar,
            lbl_mem_used,
            lbl_mem_avail,
            lbl_mem_cached,
            lbl_mem_buffers,
            lbl_mem_swap,
            disks: RefCell::new(HashMap::new()),
            nets: RefCell::new(HashMap::new()),
            gpus: RefCell::new(HashMap::new()),
        });

        {
            let st = tab.cpu_chart_stack.clone();
            tab.per_core_check.connect_toggled(move |btn| {
                st.set_visible_child_name(if btn.is_active() { "cores" } else { "overall" });
            });
        }

        tab
    }

    pub fn get_paned_position(&self) -> i32 {
        self.paned.position()
    }

    pub fn is_per_core_active(&self) -> bool {
        self.per_core_check.is_active()
    }

    fn ensure_core_charts(&self, count: usize) {
        let mut charts = self.core_charts.borrow_mut();
        if charts.len() == count || count == 0 {
            return;
        }
        for c in self.core_grid.children() {
            self.core_grid.remove(&c);
        }
        charts.clear();
        let cols = (count as f64).sqrt().ceil().max(2.0) as i32;
        for i in 0..count {
            let chart = LineChart::new("#1d8cf8", &format!("CPU {i}"), true, 56, true, false);
            self.core_grid
                .attach(&chart.widget, i as i32 % cols, i as i32 / cols, 1, 1);
            charts.push(chart);
        }
        self.core_grid.show_all();
    }

    fn ensure_disk(&self, idx: usize, d: &DiskInfo) {
        if self.disks.borrow().contains_key(&d.name) {
            return;
        }
        let page = format!("disk:{}", d.name);
        let spark = LineChart::new(DISK_COLOR, "", false, 36, true, false);
        let side_sub = gtk::Label::new(Some("0%"));
        side_sub.style_context().add_class("dim-label");
        let row = make_sidebar_row(&format!("Disk {idx} ({})", d.name), &side_sub, &spark);
        row.show_all();
        self.sidebar.add(&row);
        self.row_pages.borrow_mut().push(page.clone());

        let bx = gtk::Box::new(gtk::Orientation::Vertical, 10);
        bx.set_border_width(14);
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let tl = gtk::Label::new(None);
        tl.set_markup(&format!(
            "<span size='x-large' weight='bold'>Disk {idx} ({})</span>",
            glib::markup_escape_text(&d.name)
        ));
        hdr.pack_start(&tl, false, false, 0);
        let ml = gtk::Label::new(Some(&d.model));
        ml.set_xalign(1.0);
        ml.set_ellipsize(gtk::pango::EllipsizeMode::End);
        ml.style_context().add_class("dim-label");
        hdr.pack_end(&ml, true, true, 0);
        bx.pack_start(&hdr, false, false, 0);

        let sub = gtk::Label::new(Some("Active time % (60 seconds)"));
        sub.set_xalign(0.0);
        sub.style_context().add_class("dim-label");
        bx.pack_start(&sub, false, false, 0);

        let chart = LineChart::new(DISK_COLOR, "", true, 150, false, true);
        bx.pack_start(&chart.widget, true, true, 0);

        let st = gtk::Grid::new();
        st.set_column_spacing(10);
        st.set_row_spacing(10);
        st.set_column_homogeneous(true);
        let lbl_active = make_stat(&st, 0, 0, "Active time", "0%");
        let lbl_read = make_stat(&st, 1, 0, "Read speed", "0 B/s");
        let lbl_write = make_stat(&st, 2, 0, "Write speed", "0 B/s");
        let lbl_size = make_stat(&st, 0, 1, "Capacity", &format_bytes(d.size_bytes as f64));
        let lbl_riops = make_stat(&st, 1, 1, "Read IOPS", "0");
        let lbl_wiops = make_stat(&st, 2, 1, "Write IOPS", "0");
        let lbl_temp = make_stat(&st, 3, 0, "Temperature", "—");
        bx.pack_start(&st, false, false, 0);

        let wrapped = wrap_page(&bx);
        wrapped.show_all();
        self.detail_stack.add_named(&wrapped, &page);

        self.disks.borrow_mut().insert(
            d.name.clone(),
            DiskWidgets {
                spark,
                side_sub,
                chart,
                lbl_active,
                lbl_read,
                lbl_write,
                lbl_size,
                lbl_riops,
                lbl_wiops,
                lbl_temp,
            },
        );
    }

    fn ensure_net(&self, n: &NetInterfaceInfo) {
        if self.nets.borrow().contains_key(&n.name) {
            return;
        }
        let page = format!("net:{}", n.name);
        let friendly = friendly_net(&n.name);
        let spark = LineChart::new(NET_RX_COLOR, "", false, 36, true, false);
        let side_sub = gtk::Label::new(Some("0 B/s"));
        side_sub.style_context().add_class("dim-label");
        let row = make_sidebar_row(&friendly, &side_sub, &spark);
        row.show_all();
        self.sidebar.add(&row);
        self.row_pages.borrow_mut().push(page.clone());

        let bx = gtk::Box::new(gtk::Orientation::Vertical, 10);
        bx.set_border_width(14);
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let tl = gtk::Label::new(None);
        tl.set_markup(&format!(
            "<span size='x-large' weight='bold'>{}</span>",
            glib::markup_escape_text(&friendly)
        ));
        hdr.pack_start(&tl, false, false, 0);
        let state_lbl = gtk::Label::new(Some(if n.is_up { "Up" } else { "Down" }));
        state_lbl.set_xalign(1.0);
        state_lbl.style_context().add_class("dim-label");
        hdr.pack_end(&state_lbl, true, true, 0);
        bx.pack_start(&hdr, false, false, 0);

        let lr = gtk::Label::new(Some("Receive (download)"));
        lr.set_xalign(0.0);
        lr.style_context().add_class("dim-label");
        bx.pack_start(&lr, false, false, 0);
        let rx_chart = LineChart::new(NET_RX_COLOR, "", true, 96, false, false);
        bx.pack_start(&rx_chart.widget, true, true, 0);

        let lt = gtk::Label::new(Some("Send (upload)"));
        lt.set_xalign(0.0);
        lt.style_context().add_class("dim-label");
        bx.pack_start(&lt, false, false, 0);
        let tx_chart = LineChart::new(NET_TX_COLOR, "", true, 96, false, false);
        bx.pack_start(&tx_chart.widget, true, true, 0);

        let st = gtk::Grid::new();
        st.set_column_spacing(10);
        st.set_row_spacing(10);
        st.set_column_homogeneous(true);
        let lbl_rx = make_stat(&st, 0, 0, "Receive", "0 B/s");
        let lbl_tx = make_stat(&st, 1, 0, "Send", "0 B/s");
        let lbl_ip = make_stat(&st, 2, 0, "IPv4", &n.ipv4);
        let lbl_speed = make_stat(&st, 0, 1, "Link speed", "—");
        let lbl_tot_rx = make_stat(&st, 1, 1, "Total received", "0 B");
        let lbl_tot_tx = make_stat(&st, 2, 1, "Total sent", "0 B");
        let lbl_temp = if n.name.starts_with("wl") || n.name.starts_with("wlan") {
            Some(make_stat(&st, 3, 0, "Temperature", "—"))
        } else {
            None
        };
        bx.pack_start(&st, false, false, 0);

        let wrapped = wrap_page(&bx);
        wrapped.show_all();
        self.detail_stack.add_named(&wrapped, &page);

        self.nets.borrow_mut().insert(
            n.name.clone(),
            NetWidgets {
                spark,
                side_sub,
                rx_chart,
                tx_chart,
                state_lbl,
                lbl_rx,
                lbl_tx,
                lbl_ip,
                lbl_speed,
                lbl_tot_rx,
                lbl_tot_tx,
                lbl_temp,
            },
        );
    }

    fn ensure_gpu(&self, idx: usize, g: &GpuInfo) {
        if self.gpus.borrow().contains_key(&g.id) {
            return;
        }
        let color = GPU_COLORS[idx % GPU_COLORS.len()];
        let page = format!("gpu:{}", g.id);
        let spark = LineChart::new(color, "", false, 36, true, false);
        let side_sub = gtk::Label::new(Some("—"));
        side_sub.style_context().add_class("dim-label");
        let label = if g.short_name.is_empty() {
            format!("GPU {idx}")
        } else {
            format!("GPU {idx} · {}", g.short_name.trim_end_matches(" Graphics"))
        };
        let row = make_sidebar_row(&label, &side_sub, &spark);
        row.show_all();
        self.sidebar.add(&row);
        self.row_pages.borrow_mut().push(page.clone());

        let bx = gtk::Box::new(gtk::Orientation::Vertical, 10);
        bx.set_border_width(14);
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let tl = gtk::Label::new(None);
        tl.set_markup(&format!("<span size='x-large' weight='bold'>GPU {idx}</span>"));
        hdr.pack_start(&tl, false, false, 0);
        let nm = gtk::Label::new(Some(&g.name));
        nm.set_xalign(1.0);
        nm.set_ellipsize(gtk::pango::EllipsizeMode::End);
        nm.style_context().add_class("dim-label");
        hdr.pack_end(&nm, true, true, 0);
        bx.pack_start(&hdr, false, false, 0);

        let sub = gtk::Label::new(Some(if g.util_is_estimated {
            "Clock activity % (estimated, 60 seconds)"
        } else {
            "GPU Utilization (60 seconds)"
        }));
        sub.set_xalign(0.0);
        sub.style_context().add_class("dim-label");
        bx.pack_start(&sub, false, false, 0);

        let chart = LineChart::new(color, "", true, 150, false, true);
        bx.pack_start(&chart.widget, true, true, 0);

        let vram_bar = if g.memory_total_bytes.is_some_and(|t| t > 0) {
            let b = MemoryBar::new(color);
            bx.pack_start(&b.widget, false, false, 0);
            Some(b)
        } else {
            None
        };

        let st = gtk::Grid::new();
        st.set_column_spacing(10);
        st.set_row_spacing(10);
        st.set_column_homogeneous(true);
        let lbl_util = make_stat(&st, 0, 0, "Utilization", "—");
        let lbl_vram = make_stat(&st, 1, 0, "Dedicated VRAM", "—");
        let lbl_temp = make_stat(&st, 2, 0, "Temperature", "—");
        let lbl_power = make_stat(&st, 0, 1, "Power Draw", "—");
        let lbl_clock = make_stat(&st, 1, 1, "Clock Speed", "—");
        let lbl_driver = make_stat(&st, 2, 1, "Driver", &g.driver);
        bx.pack_start(&st, false, false, 0);

        let note_lbl = gtk::Label::new(Some(&g.note));
        note_lbl.set_xalign(0.0);
        note_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        note_lbl.style_context().add_class("dim-label");
        bx.pack_end(&note_lbl, false, false, 0);

        let wrapped = wrap_page(&bx);
        wrapped.show_all();
        self.detail_stack.add_named(&wrapped, &page);

        self.gpus.borrow_mut().insert(
            g.id.clone(),
            GpuWidgets {
                spark,
                side_sub,
                chart,
                vram_bar,
                lbl_util,
                lbl_vram,
                lbl_temp,
                lbl_power,
                lbl_clock,
                lbl_driver,
                note_lbl,
            },
        );
    }

    pub fn update_snapshot(&self, snap: &SystemSnapshot) {
        let cpu = &snap.cpu;
        let mem = &snap.memory;

        // CPU
        let ghz = cpu.freq_current_mhz / 1000.0;
        self.cpu_spark.set_data(&snap.cpu_history, None);
        self.cpu_side_sub.set_text(&if ghz > 0.0 {
            format!("{:.0}%  {:.2} GHz", cpu.total_percent, ghz)
        } else {
            format!("{:.0}%", cpu.total_percent)
        });
        self.cpu_model_lbl.set_text(&cpu.model_name);
        self.cpu_main_chart.set_data(&snap.cpu_history, None);
        self.ensure_core_charts(snap.per_core_history.len());
        {
            let charts = self.core_charts.borrow();
            for (i, hist) in snap.per_core_history.iter().enumerate() {
                if let Some(c) = charts.get(i) {
                    let pct = cpu.per_core_percent.get(i).copied().unwrap_or(0.0);
                    c.set_data(hist, Some(&format!("CPU {i}  {pct:.0}%")));
                }
            }
        }
        self.cpu_chart_stack.set_visible_child_name(
            if self.per_core_check.is_active() { "cores" } else { "overall" },
        );
        set_stat(&self.lbl_cpu_util, &format!("{:.0}%", cpu.total_percent));
        set_stat(
            &self.lbl_cpu_speed,
            &if ghz > 0.0 { format!("{ghz:.2} GHz") } else { "—".into() },
        );
        set_stat(
            &self.lbl_cpu_cores,
            &format!("{} / {}", cpu.physical_cores, cpu.logical_cores),
        );
        set_stat(
            &self.lbl_cpu_load,
            &format!("{:.1} / {:.1} / {:.1}", cpu.load_avg.0, cpu.load_avg.1, cpu.load_avg.2),
        );
        set_stat(&self.lbl_cpu_procs, &cpu.total_processes.to_string());
        set_stat(&self.lbl_cpu_threads, &cpu.total_threads.to_string());
        set_stat(&self.lbl_cpu_uptime, &format_uptime(cpu.uptime_seconds));
        set_stat(
            &self.lbl_cpu_temp,
            &snap
                .sensors
                .cpu_temp_c
                .map(|t| format!("{t:.0} °C"))
                .unwrap_or_else(|| "—".into()),
        );

        // Memory
        let used_gb = mem.used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let total_gb = mem.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        self.mem_spark.set_data(&snap.mem_history, None);
        self.mem_side_sub
            .set_text(&format!("{used_gb:.1}/{total_gb:.1} GB ({:.0}%)", mem.percent));
        self.mem_total_lbl.set_text(&format!("{total_gb:.1} GB total"));
        self.mem_main_chart.set_data(&snap.mem_history, None);
        self.mem_bar
            .set_values(mem.used_bytes as f64, mem.total_bytes as f64);
        set_stat(
            &self.lbl_mem_used,
            &format!("{} ({:.0}%)", format_bytes(mem.used_bytes as f64), mem.percent),
        );
        set_stat(&self.lbl_mem_avail, &format_bytes(mem.available_bytes as f64));
        set_stat(&self.lbl_mem_cached, &format_bytes(mem.cached_bytes as f64));
        set_stat(&self.lbl_mem_buffers, &format_bytes(mem.buffers_bytes as f64));
        set_stat(
            &self.lbl_mem_swap,
            &format!(
                "{} / {}",
                format_bytes(mem.swap_used_bytes as f64),
                format_bytes(mem.swap_total_bytes as f64)
            ),
        );

        // Disks
        for (i, d) in snap.disks.iter().enumerate() {
            self.ensure_disk(i, d);
            let hist = snap.disk_histories.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
            if let Some(w) = self.disks.borrow().get(&d.name) {
                w.spark.set_data(hist, None);
                w.chart.set_data(hist, None);
                w.side_sub.set_text(&format!(
                    "{:.0}%  R:{}",
                    d.active_percent,
                    format_rate(Some(d.read_bps))
                ));
                set_stat(&w.lbl_active, &format!("{:.0}%", d.active_percent));
                set_stat(&w.lbl_read, &format_rate(Some(d.read_bps)));
                set_stat(&w.lbl_write, &format_rate(Some(d.write_bps)));
                set_stat(&w.lbl_size, &format_bytes(d.size_bytes as f64));
                set_stat(&w.lbl_riops, &format!("{:.0}", d.read_iops));
                set_stat(&w.lbl_wiops, &format!("{:.0}", d.write_iops));
                let dt = if d.name.starts_with("nvme") {
                    snap.sensors.nvme_temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "—".into())
                } else {
                    "—".into()
                };
                set_stat(&w.lbl_temp, &dt);
            }
        }

        // Networks
        for (i, n) in snap.networks.iter().enumerate() {
            self.ensure_net(n);
            let rxh = snap.net_rx_histories.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
            let txh = snap.net_tx_histories.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
            let rx_n = normalize_rates(rxh);
            let tx_n = normalize_rates(txh);
            let rx_peak = rxh.iter().copied().fold(0.0_f64, f64::max);
            let tx_peak = txh.iter().copied().fold(0.0_f64, f64::max);
            if let Some(w) = self.nets.borrow().get(&n.name) {
                w.spark.set_data(&rx_n, None);
                w.rx_chart
                    .set_data(&rx_n, Some(&format!("Peak: {}", format_rate(Some(rx_peak)))));
                w.tx_chart
                    .set_data(&tx_n, Some(&format!("Peak: {}", format_rate(Some(tx_peak)))));
                w.side_sub.set_text(&format!(
                    "↓{} ↑{}",
                    format_rate(Some(n.rx_bps)),
                    format_rate(Some(n.tx_bps))
                ));
                w.state_lbl.set_text(if n.is_up { "Up" } else { "Down" });
                set_stat(&w.lbl_rx, &format_rate(Some(n.rx_bps)));
                set_stat(&w.lbl_tx, &format_rate(Some(n.tx_bps)));
                set_stat(&w.lbl_ip, &n.ipv4);
                set_stat(
                    &w.lbl_speed,
                    &n.speed_mbps.map(|s| format!("{s} Mbps")).unwrap_or_else(|| "—".into()),
                );
                set_stat(&w.lbl_tot_rx, &format_bytes(n.total_rx_bytes as f64));
                set_stat(&w.lbl_tot_tx, &format_bytes(n.total_tx_bytes as f64));
                if let Some(ref lt) = w.lbl_temp {
                    let wt = snap.sensors.wifi_temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "—".into());
                    set_stat(lt, &wt);
                }
            }
        }

        // GPUs
        for (i, g) in snap.gpus.iter().enumerate() {
            self.ensure_gpu(i, g);
            let hist = snap.gpu_histories.get(i).map(|v| v.as_slice()).unwrap_or(&[]);
            if let Some(w) = self.gpus.borrow().get(&g.id) {
                w.spark.set_data(hist, None);
                w.chart.set_data(hist, None);
                let util_txt = match g.utilization_percent {
                    Some(u) if g.util_is_estimated => format!("~{u:.0}%"),
                    Some(u) => format!("{u:.0}%"),
                    None => "N/A".into(),
                };
                set_stat(&w.lbl_util, &util_txt);
                let temp_txt = g
                    .temperature_c
                    .map(|t| format!("{t:.0} °C"))
                    .unwrap_or_else(|| "—".into());
                set_stat(&w.lbl_temp, &temp_txt);
                if g.temperature_c.is_some() {
                    w.side_sub.set_text(&format!("{util_txt} ({temp_txt})"));
                } else if let Some(clk) = g.clock_mhz {
                    w.side_sub.set_text(&format!("{util_txt} ({clk} MHz)"));
                } else {
                    w.side_sub.set_text(&util_txt);
                }
                let vram_txt = match (g.memory_used_bytes, g.memory_total_bytes) {
                    (Some(u), Some(t)) if t > 0 => {
                        if let Some(ref b) = w.vram_bar {
                            b.set_values(u as f64, t as f64);
                        }
                        format!("{} / {}", format_bytes(u as f64), format_bytes(t as f64))
                    }
                    _ if g.vendor == "intel" => "Shared".into(),
                    _ => "—".into(),
                };
                set_stat(&w.lbl_vram, &vram_txt);
                set_stat(
                    &w.lbl_power,
                    &g.power_watts
                        .map(|p| format!("{p:.1} W"))
                        .unwrap_or_else(|| "—".into()),
                );
                let clk_txt = match (g.clock_mhz, g.clock_max_mhz) {
                    (Some(c), Some(m)) => format!("{c} / {m} MHz"),
                    (Some(c), None) => format!("{c} MHz"),
                    _ => "—".into(),
                };
                set_stat(&w.lbl_clock, &clk_txt);
                set_stat(&w.lbl_driver, &g.driver);
                w.note_lbl.set_text(&g.note);
            }
        }
    }
}
