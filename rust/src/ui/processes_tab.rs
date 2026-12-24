//! Processes tab with grouped Apps view, search, sorting, Disk/Network/GPU columns, and End Task.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use glib::Type;
use gtk::prelude::*;

use crate::core::actions::send_signal;
use crate::core::bg;
use crate::format::{format_bytes, format_rate};
use crate::models::{ProcessInfo, SystemSnapshot};

const COL_KEY: i32 = 0;
const COL_ICON: i32 = 1;
const COL_NAME: i32 = 2;
const COL_PID_TXT: i32 = 3;
const COL_USER: i32 = 4;
const COL_CPU_VAL: i32 = 5;
const COL_CPU_TXT: i32 = 6;
const COL_MEM_VAL: i32 = 7;
const COL_MEM_TXT: i32 = 8;
const COL_IO_VAL: i32 = 9;
const COL_IO_TXT: i32 = 10;
const COL_NET_VAL: i32 = 11;
const COL_NET_TXT: i32 = 12;
const COL_GPU_VAL: i32 = 13;
const COL_GPU_TXT: i32 = 14;
const COL_STATUS: i32 = 15;
const COL_PIDS_CSV: i32 = 16;
const COL_IS_GROUP: i32 = 17;

pub struct ProcessesTab {
    pub widget: gtk::Box,
    store: gtk::TreeStore,
    row_iters: RefCell<HashMap<String, gtk::TreeIter>>,
    row_fingerprints: RefCell<HashMap<String, String>>,
    last_snapshot: Rc<RefCell<Option<SystemSnapshot>>>,
    group_by_app: Rc<RefCell<bool>>,
    search: gtk::SearchEntry,
    count_label: gtk::Label,
    feedback_label: gtk::Label,
    icon_cache: RefCell<HashMap<String, String>>,
    icon_theme: Option<gtk::IconTheme>,
    tree: gtk::TreeView,
}

impl ProcessesTab {
    pub fn new(initial_group: bool) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_border_width(8);

        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search processes or PID (Ctrl+F)"));
        search.set_width_chars(22);
        search.set_max_width_chars(38);
        toolbar.pack_start(&search, true, true, 0);

        let group_check = gtk::CheckButton::with_label("Group by App");
        group_check.set_active(initial_group);
        toolbar.pack_start(&group_check, false, false, 4);

        let count_label = gtk::Label::new(Some("0 processes"));
        count_label.style_context().add_class("dim-label");
        toolbar.pack_end(&count_label, false, false, 0);
        root.pack_start(&toolbar, false, false, 0);

        let store = gtk::TreeStore::new(&[
            Type::STRING, // 0 key
            Type::STRING, // 1 icon
            Type::STRING, // 2 name
            Type::STRING, // 3 pid_txt
            Type::STRING, // 4 user
            Type::F64,    // 5 cpu_val
            Type::STRING, // 6 cpu_txt
            Type::I64,    // 7 mem_val
            Type::STRING, // 8 mem_txt
            Type::F64,    // 9 io_val
            Type::STRING, // 10 io_txt
            Type::F64,    // 11 net_val
            Type::STRING, // 12 net_txt
            Type::F64,    // 13 gpu_val
            Type::STRING, // 14 gpu_txt
            Type::STRING, // 15 status
            Type::STRING, // 16 pids_csv
            Type::BOOL,   // 17 is_group
        ]);
        store.set_sort_column_id(gtk::SortColumn::Index(COL_CPU_VAL as u32), gtk::SortType::Descending);

        let tree = gtk::TreeView::with_model(&store);
        tree.set_headers_visible(true);
        tree.set_enable_search(false);

        // Name column (icon + text)
        let col_name = gtk::TreeViewColumn::new();
        col_name.set_title("Name");
        col_name.set_resizable(true);
        col_name.set_expand(true);
        col_name.set_min_width(210);
        col_name.set_sort_column_id(COL_NAME);
        let ir = gtk::CellRendererPixbuf::new();
        ir.set_property("stock-size", 1u32); // GTK_ICON_SIZE_MENU
        gtk::prelude::CellLayoutExt::pack_start(&col_name, &ir, false);
        gtk::prelude::CellLayoutExt::add_attribute(&col_name, &ir, "icon-name", COL_ICON);
        let tr = gtk::CellRendererText::new();
        tr.set_ellipsize(gtk::pango::EllipsizeMode::End);
        gtk::prelude::CellLayoutExt::pack_start(&col_name, &tr, true);
        gtk::prelude::CellLayoutExt::add_attribute(&col_name, &tr, "text", COL_NAME);
        tree.append_column(&col_name);

        for (title, txt_col, sort_col, min_w, align) in [
            ("PID", COL_PID_TXT, COL_PID_TXT, 68, 1.0_f32),
            ("User", COL_USER, COL_USER, 84, 0.0),
            ("CPU", COL_CPU_TXT, COL_CPU_VAL, 72, 1.0),
            ("Memory", COL_MEM_TXT, COL_MEM_VAL, 88, 1.0),
            ("Disk I/O", COL_IO_TXT, COL_IO_VAL, 94, 1.0),
            ("Network", COL_NET_TXT, COL_NET_VAL, 94, 1.0),
            ("GPU", COL_GPU_TXT, COL_GPU_VAL, 92, 1.0),
            ("Status", COL_STATUS, COL_STATUS, 76, 0.0),
        ] {
            let r = gtk::CellRendererText::new();
            gtk::prelude::CellRendererExt::set_alignment(&r, align, 0.5);
            let c = gtk::TreeViewColumn::new();
            c.set_title(title);
            c.set_resizable(true);
            c.set_min_width(min_w);
            c.set_alignment(align);
            c.set_sort_column_id(sort_col);
            gtk::prelude::CellLayoutExt::pack_start(&c, &r, true);
            gtk::prelude::CellLayoutExt::add_attribute(&c, &r, "text", txt_col);
            tree.append_column(&c);
        }

        let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        scroller.set_shadow_type(gtk::ShadowType::In);
        scroller.add(&tree);
        root.pack_start(&scroller, true, true, 0);

        let action_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let feedback_label = gtk::Label::new(Some(""));
        feedback_label.set_xalign(0.0);
        feedback_label.style_context().add_class("dim-label");
        action_bar.pack_start(&feedback_label, true, true, 0);

        let props_btn = gtk::Button::with_label("Properties");
        let force_btn = gtk::Button::with_label("Force Kill");
        let end_btn = gtk::Button::with_label("End Task");
        end_btn.style_context().add_class("destructive-action");
        for b in [&props_btn, &force_btn, &end_btn] {
            b.style_context().add_class("sp-btn");
        }
        props_btn.set_sensitive(false);
        force_btn.set_sensitive(false);
        end_btn.set_sensitive(false);
        action_bar.pack_end(&end_btn, false, false, 0);
        action_bar.pack_end(&force_btn, false, false, 0);
        action_bar.pack_end(&props_btn, false, false, 0);
        root.pack_start(&action_bar, false, false, 0);

        let tab = Rc::new(Self {
            widget: root,
            store,
            row_iters: RefCell::new(HashMap::new()),
            row_fingerprints: RefCell::new(HashMap::new()),
            last_snapshot: Rc::new(RefCell::new(None)),
            group_by_app: Rc::new(RefCell::new(initial_group)),
            search,
            count_label,
            feedback_label,
            icon_cache: RefCell::new(HashMap::new()),
            icon_theme: gtk::IconTheme::default(),
            tree,
        });

        {
            let e = end_btn.clone();
            let f = force_btn.clone();
            let p = props_btn.clone();
            tab.tree.selection().connect_changed(move |sel| {
                let selected = sel.selected();
                let en = selected.is_some();
                e.set_sensitive(en);
                f.set_sensitive(en);
                if let Some((model, iter)) = selected {
                    let is_grp = model.value(&iter, COL_IS_GROUP).get::<bool>().unwrap_or(false);
                    p.set_sensitive(!is_grp);
                } else {
                    p.set_sensitive(false);
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            props_btn.connect_clicked(move |_| t.show_selected_properties());
        }
        {
            let t = Rc::clone(&tab);
            tab.tree.connect_button_press_event(move |tree, ev| {
                if ev.button() == 3 {
                    let (x, y) = ev.position();
                    if let Some((Some(path), _, _, _)) = tree.path_at_pos(x as i32, y as i32) {
                        tree.selection().select_path(&path);
                        let menu = gtk::Menu::new();
                        let end_i = gtk::MenuItem::with_label("End Task (SIGTERM)");
                        let kill_i = gtk::MenuItem::with_label("Force Kill (SIGKILL)");
                        let props_i = gtk::MenuItem::with_label("Properties…");
                        {
                            let tt = Rc::clone(&t);
                            end_i.connect_activate(move |_| tt.kill_selected(false));
                        }
                        {
                            let tt = Rc::clone(&t);
                            kill_i.connect_activate(move |_| tt.kill_selected(true));
                        }
                        {
                            let tt = Rc::clone(&t);
                            props_i.connect_activate(move |_| tt.show_selected_properties());
                        }
                        menu.append(&end_i);
                        menu.append(&kill_i);
                        menu.append(&gtk::SeparatorMenuItem::new());
                        menu.append(&props_i);
                        menu.show_all();
                        menu.popup_at_pointer(Some(ev));
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }
        {
            let t = Rc::clone(&tab);
            end_btn.connect_clicked(move |_| t.kill_selected(false));
        }
        {
            let t = Rc::clone(&tab);
            force_btn.connect_clicked(move |_| t.kill_selected(true));
        }
        {
            let t = Rc::clone(&tab);
            tab.search.connect_search_changed(move |_| {
                if let Some(snap) = t.last_snapshot.borrow().clone() {
                    t.update_snapshot(&snap);
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            group_check.connect_toggled(move |btn| {
                *t.group_by_app.borrow_mut() = btn.is_active();
                t.store.clear();
                t.row_iters.borrow_mut().clear();
                t.row_fingerprints.borrow_mut().clear();
                if let Some(snap) = t.last_snapshot.borrow().clone() {
                    t.update_snapshot(&snap);
                }
            });
        }

        tab
    }

    pub fn sort_state(&self) -> String {
        match self.store.sort_column_id() {
            Some((gtk::SortColumn::Index(c), order)) => format!(
                "{c}:{}",
                if order == gtk::SortType::Descending { "desc" } else { "asc" }
            ),
            _ => "5:desc".into(),
        }
    }

    pub fn set_sort_state(&self, state: &str) {
        if let Some((col, desc)) = crate::config::parse_sort(state) {
            if col < self.store.n_columns() as u32 {
                self.store.set_sort_column_id(
                    gtk::SortColumn::Index(col),
                    if desc { gtk::SortType::Descending } else { gtk::SortType::Ascending },
                );
            }
        }
    }

    pub fn is_group_by_app(&self) -> bool {
        *self.group_by_app.borrow()
    }

    pub fn focus_search(&self) {
        self.search.grab_focus();
    }

    pub fn show_selected_properties(&self) {
        let Some((model, iter)) = self.tree.selection().selected() else {
            return;
        };
        if model.value(&iter, COL_IS_GROUP).get::<bool>().unwrap_or(false) {
            return;
        }
        let pid_str = model
            .value(&iter, COL_PIDS_CSV)
            .get::<String>()
            .unwrap_or_default();
        let Ok(pid) = pid_str.parse::<i32>() else {
            return;
        };
        let proc_info = self
            .last_snapshot
            .borrow()
            .as_ref()
            .and_then(|s| s.processes.iter().find(|p| p.pid == pid).cloned());
        let Some(p) = proc_info else { return };

        let parent = self
            .widget
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());
        let dlg = gtk::Dialog::with_buttons(
            Some(&format!("Properties — {}", p.name)),
            parent.as_ref(),
            gtk::DialogFlags::MODAL,
            &[("Close", gtk::ResponseType::Close)],
        );
        dlg.set_default_size(520, 340);

        let grid = gtk::Grid::new();
        grid.set_column_spacing(14);
        grid.set_row_spacing(6);
        grid.set_border_width(14);

        let net_txt = match (p.net_rx_bps, p.net_tx_bps) {
            (Some(r), Some(t)) => format!("↓{}  ↑{}", format_rate(Some(r)), format_rate(Some(t))),
            _ => "—".into(),
        };
        let gpu_txt = match p.gpu_percent {
            Some(u) => format!(
                "{u:.0}% ({})",
                if p.gpu_name.is_empty() { "GPU" } else { &p.gpu_name }
            ),
            None => "—".into(),
        };
        let vram_txt = p
            .gpu_mem_bytes
            .map(|b| format_bytes(b as f64))
            .unwrap_or_else(|| "—".into());

        let rows: Vec<(&str, String)> = vec![
            ("Name", p.name.clone()),
            ("App Group", p.group_name.clone()),
            ("Type", if p.is_app { "Application".into() } else { "Background".into() }),
            ("PID / PPID", format!("{} / {}", p.pid, p.ppid)),
            ("User", p.user.clone()),
            ("Status", p.status.clone()),
            ("CPU", format!("{:.1}%", p.cpu_percent)),
            (
                "Memory (RSS)",
                format!("{} ({:.1}%)", format_bytes(p.memory_bytes as f64), p.memory_percent),
            ),
            ("Threads", p.num_threads.to_string()),
            ("Disk Read", format_rate(p.read_bps)),
            ("Disk Write", format_rate(p.write_bps)),
            ("Network", net_txt),
            ("GPU", gpu_txt),
            ("GPU Memory", vram_txt),
            (
                "Command Line",
                if p.cmdline.is_empty() { "(empty)".into() } else { p.cmdline.clone() },
            ),
        ];

        for (idx, (label, val)) in rows.into_iter().enumerate() {
            let l = gtk::Label::new(Some(&format!("{label}:")));
            l.set_xalign(1.0);
            l.style_context().add_class("dim-label");
            let v = gtk::Label::new(Some(&val));
            v.set_xalign(0.0);
            v.set_selectable(true);
            v.set_line_wrap(true);
            v.set_max_width_chars(48);
            grid.attach(&l, 0, idx as i32, 1, 1);
            grid.attach(&v, 1, idx as i32, 1, 1);
        }
        dlg.content_area().add(&grid);
        dlg.show_all();
        dlg.run();
        dlg.close();
    }

    pub fn kill_selected(&self, force: bool) {
        let Some((model, iter)) = self.tree.selection().selected() else {
            return;
        };
        let name = model.value(&iter, COL_NAME).get::<String>().unwrap_or_default();
        let csv = model
            .value(&iter, COL_PIDS_CSV)
            .get::<String>()
            .unwrap_or_default();
        let pids: Vec<i32> = csv.split(',').filter_map(|s| s.parse().ok()).collect();
        if pids.is_empty() {
            return;
        }
        let parent = self
            .tree
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());
        let dlg = gtk::MessageDialog::new(
            parent.as_ref(),
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::YesNo,
            &format!(
                "{} \"{}\"{}?",
                if force { "Force kill" } else { "End" },
                name,
                if pids.len() > 1 {
                    format!(" ({} processes)", pids.len())
                } else {
                    String::new()
                }
            ),
        );
        if force {
            dlg.set_secondary_text(Some(
                "Force kill stops the process immediately; unsaved work in it is lost.",
            ));
        }
        let resp = dlg.run();
        dlg.close();
        if resp != gtk::ResponseType::Yes {
            return;
        }
        let fb = self.feedback_label.clone();
        fb.set_text("Working… (an authorization prompt may be open)");
        let n = pids.len();
        bg::run(move || send_signal(&pids, force), move |r| match r {
            Ok(()) => fb.set_text(&format!(
                "Sent {} to {} ({} PID).",
                if force { "SIGKILL" } else { "SIGTERM" },
                name,
                n
            )),
            Err(e) => fb.set_text(&format!("Failed: {e}")),
        });
    }

    fn resolve_icon(&self, name: &str) -> String {
        if let Some(cached) = self.icon_cache.borrow().get(name) {
            return cached.clone();
        }
        let resolved = if !name.is_empty()
            && self.icon_theme.as_ref().is_some_and(|th| th.has_icon(name))
        {
            name.to_string()
        } else {
            "application-x-executable".to_string()
        };
        self.icon_cache
            .borrow_mut()
            .insert(name.to_string(), resolved.clone());
        resolved
    }

    fn upsert(
        &self,
        key: &str,
        parent: Option<&gtk::TreeIter>,
        p: &ProcessInfo,
    ) -> gtk::TreeIter {
        let icon = self.resolve_icon(&p.icon_name);
        let (io_val, io_txt) = match (p.read_bps, p.write_bps) {
            (Some(r), w) => {
                let tot = r + w.unwrap_or(0.0);
                (tot, format_rate(Some(tot)))
            }
            (None, Some(w)) => (w, format_rate(Some(w))),
            (None, None) => (-1.0, "—".to_string()),
        };
        let (net_val, net_txt) = match (p.net_rx_bps, p.net_tx_bps) {
            (Some(r), t) => {
                let tot = r + t.unwrap_or(0.0);
                (tot, format_rate(Some(tot)))
            }
            (None, Some(t)) => (t, format_rate(Some(t))),
            (None, None) => (-1.0, "—".to_string()),
        };
        let (gpu_val, gpu_txt) = match p.gpu_percent {
            Some(u) => {
                let txt = if let Some(fb) = p.gpu_mem_bytes.filter(|&b| b > 0) {
                    format!("{u:.0}% ({})", format_bytes(fb as f64))
                } else {
                    format!("{u:.0}%")
                };
                (u, txt)
            }
            None => (-1.0, "—".to_string()),
        };
        let pid_txt = p.pid.to_string();
        let cpu_txt = format!("{:.1}%", p.cpu_percent);
        let mem_val = p.memory_bytes as i64;
        let mem_txt = format_bytes(p.memory_bytes as f64);

        let fp = format!(
            "{}|{}|{}|{}|{}|{}",
            cpu_txt, mem_txt, io_txt, net_txt, gpu_txt, p.status
        );
        {
            let mut fps = self.row_fingerprints.borrow_mut();
            if fps.get(key).is_some_and(|old| old == &fp) && self.row_iters.borrow().contains_key(key) {
                return *self.row_iters.borrow().get(key).unwrap();
            }
            fps.insert(key.to_string(), fp);
        }

        let iter = self.get_or_append_iter(key, parent);
        self.store.set(
            &iter,
            &[
                (COL_KEY as u32, &key),
                (COL_ICON as u32, &icon),
                (COL_NAME as u32, &p.name),
                (COL_PID_TXT as u32, &pid_txt),
                (COL_USER as u32, &p.user),
                (COL_CPU_VAL as u32, &p.cpu_percent),
                (COL_CPU_TXT as u32, &cpu_txt),
                (COL_MEM_VAL as u32, &mem_val),
                (COL_MEM_TXT as u32, &mem_txt),
                (COL_IO_VAL as u32, &io_val),
                (COL_IO_TXT as u32, &io_txt),
                (COL_NET_VAL as u32, &net_val),
                (COL_NET_TXT as u32, &net_txt),
                (COL_GPU_VAL as u32, &gpu_val),
                (COL_GPU_TXT as u32, &gpu_txt),
                (COL_STATUS as u32, &p.status),
                (COL_PIDS_CSV as u32, &pid_txt),
                (COL_IS_GROUP as u32, &false),
            ],
        );
        iter
    }

    fn get_or_append_iter(&self, key: &str, parent: Option<&gtk::TreeIter>) -> gtk::TreeIter {
        let mut map = self.row_iters.borrow_mut();
        if let Some(it) = map.get(key) {
            if self.store.iter_is_valid(it) {
                return *it;
            }
        }
        let it = self.store.append(parent);
        map.insert(key.to_string(), it);
        it
    }

    pub fn update_snapshot(&self, snapshot: &SystemSnapshot) {
        *self.last_snapshot.borrow_mut() = Some(snapshot.clone());
        let q = self.search.text().to_string().to_lowercase();
        let filtered: Vec<&ProcessInfo> = snapshot
            .processes
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.group_name.to_lowercase().contains(&q)
                    || p.pid.to_string().contains(&q)
                    || p.user.to_lowercase().contains(&q)
                    || p.cmdline.to_lowercase().contains(&q)
            })
            .collect();

        if q.is_empty() {
            self.count_label
                .set_text(&format!("{} processes", snapshot.processes.len()));
        } else {
            self.count_label.set_text(&format!(
                "{} / {} processes",
                filtered.len(),
                snapshot.processes.len()
            ));
        }

        let mut active_keys: HashSet<String> = HashSet::new();
        if *self.group_by_app.borrow() {
            let mut groups: HashMap<&str, Vec<&ProcessInfo>> = HashMap::new();
            for p in &filtered {
                groups.entry(p.group_key.as_str()).or_default().push(p);
            }
            for (gkey, members) in groups {
                if members.len() == 1 {
                    let p = members[0];
                    let key = format!("pid:{}", p.pid);
                    active_keys.insert(key.clone());
                    self.upsert(&key, None, p);
                } else {
                    let first = members[0];
                    let g_row_key = format!("grp:{gkey}");
                    active_keys.insert(g_row_key.clone());
                    let tot_cpu: f64 = members.iter().map(|m| m.cpu_percent).sum();
                    let tot_mem: i64 = members.iter().map(|m| m.memory_bytes as i64).sum();
                    let io_vals: Vec<f64> = members
                        .iter()
                        .filter_map(|m| match (m.read_bps, m.write_bps) {
                            (Some(r), Some(w)) => Some(r + w),
                            (Some(r), None) => Some(r),
                            (None, Some(w)) => Some(w),
                            _ => None,
                        })
                        .collect();
                    let (tot_io, io_txt) = if io_vals.is_empty() {
                        (-1.0, "—".into())
                    } else {
                        let s: f64 = io_vals.iter().sum();
                        (s, format_rate(Some(s)))
                    };
                    let net_vals: Vec<f64> = members
                        .iter()
                        .filter_map(|m| match (m.net_rx_bps, m.net_tx_bps) {
                            (Some(r), Some(t)) => Some(r + t),
                            (Some(r), None) => Some(r),
                            (None, Some(t)) => Some(t),
                            _ => None,
                        })
                        .collect();
                    let (tot_net, net_txt) = if net_vals.is_empty() {
                        (-1.0, "—".into())
                    } else {
                        let s: f64 = net_vals.iter().sum();
                        (s, format_rate(Some(s)))
                    };
                    let gpu_vals: Vec<f64> = members.iter().filter_map(|m| m.gpu_percent).collect();
                    let (tot_gpu, gpu_txt) = if gpu_vals.is_empty() {
                        (-1.0, "—".into())
                    } else {
                        let s: f64 = gpu_vals.iter().sum::<f64>().min(100.0);
                        let vram: u64 = members.iter().filter_map(|m| m.gpu_mem_bytes).sum();
                        let txt = if vram > 0 {
                            format!("{s:.0}% ({})", format_bytes(vram as f64))
                        } else {
                            format!("{s:.0}%")
                        };
                        (s, txt)
                    };
                    let pids_csv = members
                        .iter()
                        .map(|m| m.pid.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    let users: HashSet<&str> = members.iter().map(|m| m.user.as_str()).collect();
                    let user_txt = if users.len() == 1 {
                        members[0].user.clone()
                    } else {
                        "multiple".into()
                    };
                    let g_title = format!("{} ({})", first.group_name, members.len());
                    let g_pid = format!("{} proc", members.len());
                    let g_cpu_txt = format!("{tot_cpu:.1}%");
                    let g_mem_txt = format_bytes(tot_mem as f64);
                    let g_icon = self.resolve_icon(&first.icon_name);
                    let g_status = if members.iter().any(|m| m.status == "running") {
                        "running"
                    } else {
                        "sleeping"
                    };

                    let p_iter = self.get_or_append_iter(&g_row_key, None);
                    self.store.set(
                        &p_iter,
                        &[
                            (COL_KEY as u32, &g_row_key),
                            (COL_ICON as u32, &g_icon),
                            (COL_NAME as u32, &g_title),
                            (COL_PID_TXT as u32, &g_pid),
                            (COL_USER as u32, &user_txt),
                            (COL_CPU_VAL as u32, &tot_cpu),
                            (COL_CPU_TXT as u32, &g_cpu_txt),
                            (COL_MEM_VAL as u32, &tot_mem),
                            (COL_MEM_TXT as u32, &g_mem_txt),
                            (COL_IO_VAL as u32, &tot_io),
                            (COL_IO_TXT as u32, &io_txt),
                            (COL_NET_VAL as u32, &tot_net),
                            (COL_NET_TXT as u32, &net_txt),
                            (COL_GPU_VAL as u32, &tot_gpu),
                            (COL_GPU_TXT as u32, &gpu_txt),
                            (COL_STATUS as u32, &g_status),
                            (COL_PIDS_CSV as u32, &pids_csv),
                            (COL_IS_GROUP as u32, &true),
                        ],
                    );
                    for m in members {
                        let ck = format!("child:{gkey}:{}", m.pid);
                        active_keys.insert(ck.clone());
                        self.upsert(&ck, Some(&p_iter), m);
                    }
                }
            }
        } else {
            for p in &filtered {
                let key = format!("pid:{}", p.pid);
                active_keys.insert(key.clone());
                self.upsert(&key, None, p);
            }
        }

        let mut stale: Vec<String> = self
            .row_iters
            .borrow()
            .keys()
            .filter(|k| !active_keys.contains(*k))
            .cloned()
            .collect();
        stale.sort_by_key(|k| if k.starts_with("child:") { 0 } else { 1 });
        let mut map = self.row_iters.borrow_mut();
        let mut fps = self.row_fingerprints.borrow_mut();
        for k in stale {
            fps.remove(&k);
            if let Some(it) = map.remove(&k) {
                if self.store.iter_is_valid(&it) {
                    self.store.remove(&it);
                }
            }
        }
    }
}
