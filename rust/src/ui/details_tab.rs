//! Details tab: flat & Tree View power-user process table with renice, pause/resume, copy cmd.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use glib::Type;
use gtk::prelude::*;

use crate::core::bg;
use crate::core::actions::{collect_process_tree, pause_resume, send_signal, set_nice};
use crate::format::{format_bytes, format_rate};
use crate::models::{ProcessInfo, SystemSnapshot};

pub struct DetailsTab {
    pub widget: gtk::Box,
    store: gtk::TreeStore,
    tree: gtk::TreeView,
    row_iters: RefCell<HashMap<i32, gtk::TreeIter>>,
    row_fingerprints: RefCell<HashMap<i32, String>>,
    procs_by_pid: Rc<RefCell<HashMap<i32, ProcessInfo>>>,
    last_snapshot: Rc<RefCell<Option<SystemSnapshot>>>,
    tree_mode: Rc<RefCell<bool>>,
    search: gtk::SearchEntry,
    count_label: gtk::Label,
    feedback_label: gtk::Label,
}

impl DetailsTab {
    pub fn new() -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_border_width(8);

        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Filter by PID, name, user, or command…"));
        search.set_width_chars(22);
        search.set_max_width_chars(40);
        toolbar.pack_start(&search, true, true, 0);

        let tree_check = gtk::CheckButton::with_label("Tree View");
        toolbar.pack_start(&tree_check, false, false, 4);

        let count_label = gtk::Label::new(Some("0 processes"));
        count_label.style_context().add_class("dim-label");
        toolbar.pack_end(&count_label, false, false, 0);
        root.pack_start(&toolbar, false, false, 0);

        let store = gtk::TreeStore::new(&[
            Type::I32,    // 0 pid
            Type::I32,    // 1 ppid
            Type::STRING, // 2 name
            Type::STRING, // 3 user
            Type::I32,    // 4 nice
            Type::F64,    // 5 cpu_val
            Type::STRING, // 6 cpu_txt
            Type::I64,    // 7 rss_val
            Type::STRING, // 8 rss_txt
            Type::I64,    // 9 vms_val
            Type::STRING, // 10 vms_txt
            Type::U64,    // 11 threads
            Type::F64,    // 12 net_val
            Type::STRING, // 13 net_txt
            Type::F64,    // 14 gpu_val
            Type::STRING, // 15 gpu_txt
            Type::STRING, // 16 status
            Type::STRING, // 17 cmd
        ]);
        store.set_sort_column_id(gtk::SortColumn::Index(0), gtk::SortType::Ascending);

        let tree = gtk::TreeView::with_model(&store);
        tree.set_headers_visible(true);
        for (title, txt_col, sort_col, min_w, align, expand) in [
            ("PID", 0, 0, 68, 1.0_f32, false),
            ("PPID", 1, 1, 68, 1.0, false),
            ("Name", 2, 2, 150, 0.0, false),
            ("User", 3, 3, 84, 0.0, false),
            ("Nice", 4, 4, 54, 1.0, false),
            ("CPU", 6, 5, 72, 1.0, false),
            ("RSS", 8, 7, 84, 1.0, false),
            ("VMS", 10, 9, 84, 1.0, false),
            ("Threads", 11, 11, 68, 1.0, false),
            ("Network", 13, 12, 88, 1.0, false),
            ("GPU", 15, 14, 80, 1.0, false),
            ("Status", 16, 16, 78, 0.0, false),
            ("Command Line", 17, 17, 240, 0.0, true),
        ] {
            let r = gtk::CellRendererText::new();
            gtk::prelude::CellRendererExt::set_alignment(&r, align, 0.5);
            r.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let c = gtk::TreeViewColumn::new();
            c.set_title(title);
            c.set_resizable(true);
            c.set_min_width(min_w);
            c.set_expand(expand);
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

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let feedback_label = gtk::Label::new(Some(""));
        feedback_label.set_xalign(0.0);
        feedback_label.style_context().add_class("dim-label");
        bar.pack_start(&feedback_label, true, true, 0);

        let btn_copy = gtk::Button::with_label("Copy Cmd");
        let btn_pause = gtk::Button::with_label("Pause");
        let btn_resume = gtk::Button::with_label("Resume");
        let btn_nice = gtk::Button::with_label("Renice…");
        let btn_tree_kill = gtk::Button::with_label("Kill Tree");
        let btn_kill = gtk::Button::with_label("End Task");
        btn_tree_kill.style_context().add_class("destructive-action");
        btn_kill.style_context().add_class("destructive-action");
        for b in [
            &btn_copy,
            &btn_pause,
            &btn_resume,
            &btn_nice,
            &btn_tree_kill,
            &btn_kill,
        ] {
            b.set_sensitive(false);
            bar.pack_end(b, false, false, 0);
        }
        root.pack_start(&bar, false, false, 0);

        let tab = Rc::new(Self {
            widget: root,
            store,
            tree,
            row_iters: RefCell::new(HashMap::new()),
            row_fingerprints: RefCell::new(HashMap::new()),
            procs_by_pid: Rc::new(RefCell::new(HashMap::new())),
            last_snapshot: Rc::new(RefCell::new(None)),
            tree_mode: Rc::new(RefCell::new(false)),
            search,
            count_label,
            feedback_label,
        });

        {
            let b = [
                btn_copy.clone(),
                btn_pause.clone(),
                btn_resume.clone(),
                btn_nice.clone(),
                btn_tree_kill.clone(),
                btn_kill.clone(),
            ];
            tab.tree.selection().connect_changed(move |sel| {
                let en = sel.selected().is_some();
                for x in &b {
                    x.set_sensitive(en);
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            tab.search.connect_search_changed(move |_| {
                if let Some(s) = t.last_snapshot.borrow().clone() {
                    t.update_snapshot(&s);
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            tree_check.connect_toggled(move |btn| {
                *t.tree_mode.borrow_mut() = btn.is_active();
                t.store.clear();
                t.row_iters.borrow_mut().clear();
                t.row_fingerprints.borrow_mut().clear();
                if let Some(s) = t.last_snapshot.borrow().clone() {
                    t.update_snapshot(&s);
                    if *t.tree_mode.borrow() {
                        t.tree.expand_all();
                    }
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            btn_copy.connect_clicked(move |_| {
                if let Some(pid) = t.selected_pid() {
                    if let Some(p) = t.procs_by_pid.borrow().get(&pid) {
                        let txt = if p.cmdline.is_empty() {
                            &p.name
                        } else {
                            &p.cmdline
                        };
                        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
                        cb.set_text(txt);
                        t.feedback_label
                            .set_text(&format!("Copied command line for PID {pid}."));
                    }
                }
            });
        }
        for (btn, do_pause) in [(&btn_pause, true), (&btn_resume, false)] {
            let t = Rc::clone(&tab);
            btn.connect_clicked(move |_| {
                if let Some(pid) = t.selected_pid() {
                    let fb = t.feedback_label.clone();
                    fb.set_text("Working… (an authorization prompt may be open)");
                    bg::run(move || pause_resume(pid, do_pause), move |r| match r {
                        Ok(()) => fb.set_text(&format!(
                            "{} PID {pid}.",
                            if do_pause { "Paused" } else { "Resumed" }
                        )),
                        Err(e) => fb.set_text(&format!("Failed: {e}")),
                    });
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            btn_kill.connect_clicked(move |_| {
                if let Some(pid) = t.selected_pid() {
                    let fb = t.feedback_label.clone();
                    fb.set_text("Working… (an authorization prompt may be open)");
                    bg::run(move || send_signal(&[pid], false), move |r| match r {
                        Ok(()) => fb.set_text(&format!("Sent SIGTERM to PID {pid}.")),
                        Err(e) => fb.set_text(&format!("Failed: {e}")),
                    });
                }
            });
        }
        {
            let t = Rc::clone(&tab);
            btn_tree_kill.connect_clicked(move |_| {
                let Some(root_pid) = t.selected_pid() else { return };
                let pairs: Vec<(i32, i32)> = t
                    .procs_by_pid
                    .borrow()
                    .values()
                    .map(|p| (p.pid, p.ppid))
                    .collect();
                let tree_pids = collect_process_tree(root_pid, &pairs);
                if tree_pids.len() > 1 {
                    let parent = t
                        .widget
                        .toplevel()
                        .and_then(|w| w.downcast::<gtk::Window>().ok());
                    let dlg = gtk::MessageDialog::new(
                        parent.as_ref(),
                        gtk::DialogFlags::MODAL,
                        gtk::MessageType::Warning,
                        gtk::ButtonsType::YesNo,
                        &format!("Kill PID {root_pid} and {} child process(es)?", tree_pids.len() - 1),
                    );
                    let resp = dlg.run();
                    dlg.close();
                    if resp != gtk::ResponseType::Yes {
                        return;
                    }
                }
                let fb = t.feedback_label.clone();
                fb.set_text("Working… (an authorization prompt may be open)");
                let n = tree_pids.len();
                bg::run(move || send_signal(&tree_pids, false), move |r| match r {
                    Ok(()) => fb.set_text(&format!("Sent SIGTERM to process tree ({n} PID).")),
                    Err(e) => fb.set_text(&format!("Failed: {e}")),
                });
            });
        }
        {
            let t = Rc::clone(&tab);
            btn_nice.connect_clicked(move |_| {
                let Some(pid) = t.selected_pid() else { return };
                let cur_nice = t
                    .procs_by_pid
                    .borrow()
                    .get(&pid)
                    .map(|p| p.nice)
                    .unwrap_or(0);
                let parent = t
                    .widget
                    .toplevel()
                    .and_then(|w| w.downcast::<gtk::Window>().ok());
                let dlg = gtk::Dialog::with_buttons(
                    Some(&format!("Renice PID {pid}")),
                    parent.as_ref(),
                    gtk::DialogFlags::MODAL,
                    &[
                        ("Cancel", gtk::ResponseType::Cancel),
                        ("Apply", gtk::ResponseType::Ok),
                    ],
                );
                let box_h = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                box_h.set_border_width(14);
                box_h.pack_start(
                    &gtk::Label::new(Some("Priority (-20 highest … 19 lowest):")),
                    false,
                    false,
                    0,
                );
                let spin = gtk::SpinButton::with_range(-20.0, 19.0, 1.0);
                spin.set_value(cur_nice as f64);
                box_h.pack_start(&spin, false, false, 0);
                dlg.content_area().add(&box_h);
                dlg.show_all();
                if dlg.run() == gtk::ResponseType::Ok {
                    let nv = spin.value() as i32;
                    let fb = t.feedback_label.clone();
                    fb.set_text("Working… (an authorization prompt may be open)");
                    bg::run(move || set_nice(pid, nv), move |r| match r {
                        Ok(()) => fb.set_text(&format!("Set PID {pid} nice={nv}.")),
                        Err(e) => fb.set_text(&format!("Failed: {e}")),
                    });
                }
                dlg.close();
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
            _ => "0:asc".into(),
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

    fn selected_pid(&self) -> Option<i32> {
        let (model, iter) = self.tree.selection().selected()?;
        model.value(&iter, 0).get::<i32>().ok()
    }

    fn write_row(&self, iter: &gtk::TreeIter, p: &ProcessInfo) {
        let cpu_txt = format!("{:.1}%", p.cpu_percent);
        let rss_i64 = p.memory_bytes as i64;
        let rss_txt = format_bytes(p.memory_bytes as f64);
        let vms_i64 = p.vms_bytes as i64;
        let vms_txt = format_bytes(p.vms_bytes as f64);
        let (net_val, net_txt) = match (p.net_rx_bps, p.net_tx_bps) {
            (Some(r), t) => {
                let tot = r + t.unwrap_or(0.0);
                (tot, format_rate(Some(tot)))
            }
            (None, Some(t)) => (t, format_rate(Some(t))),
            (None, None) => (-1.0, "—".to_string()),
        };
        let (gpu_val, gpu_txt) = match p.gpu_percent {
            Some(u) => (u, format!("{u:.0}%")),
            None => (-1.0, "—".to_string()),
        };
        // Diff-update: skip GTK TreeStore write if displayed row hasn't changed.
        let fp = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            p.ppid, p.nice, cpu_txt, rss_txt, vms_txt, p.num_threads, net_txt, gpu_txt, p.status
        );
        {
            let mut fps = self.row_fingerprints.borrow_mut();
            if fps.get(&p.pid).is_some_and(|old| old == &fp) {
                return;
            }
            fps.insert(p.pid, fp);
        }
        self.store.set(
            iter,
            &[
                (0, &p.pid),
                (1, &p.ppid),
                (2, &p.name),
                (3, &p.user),
                (4, &p.nice),
                (5, &p.cpu_percent),
                (6, &cpu_txt),
                (7, &rss_i64),
                (8, &rss_txt),
                (9, &vms_i64),
                (10, &vms_txt),
                (11, &p.num_threads),
                (12, &net_val),
                (13, &net_txt),
                (14, &gpu_val),
                (15, &gpu_txt),
                (16, &p.status),
                (17, &p.cmdline),
            ],
        );
    }

    pub fn update_snapshot(&self, snapshot: &SystemSnapshot) {
        *self.last_snapshot.borrow_mut() = Some(snapshot.clone());
        {
            let mut map = self.procs_by_pid.borrow_mut();
            map.clear();
            for p in &snapshot.processes {
                map.insert(p.pid, p.clone());
            }
        }
        let q = self.search.text().to_string().to_lowercase();
        let filtered: Vec<&ProcessInfo> = snapshot
            .processes
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.pid.to_string().contains(&q)
                    || p.name.to_lowercase().contains(&q)
                    || p.user.to_lowercase().contains(&q)
                    || p.cmdline.to_lowercase().contains(&q)
            })
            .collect();

        if *self.tree_mode.borrow() && q.is_empty() {
            self.update_tree(&filtered);
        } else {
            self.update_flat(&filtered);
        }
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
    }

    fn update_flat(&self, procs: &[&ProcessInfo]) {
        let mut active = HashSet::new();
        for p in procs {
            active.insert(p.pid);
            let iter = {
                let mut m = self.row_iters.borrow_mut();
                if let Some(it) = m.get(&p.pid) {
                    if self.store.iter_is_valid(it) {
                        *it
                    } else {
                        let nit = self.store.append(None);
                        m.insert(p.pid, nit);
                        nit
                    }
                } else {
                    let nit = self.store.append(None);
                    m.insert(p.pid, nit);
                    nit
                }
            };
            self.write_row(&iter, p);
        }
        let stale: Vec<i32> = self
            .row_iters
            .borrow()
            .keys()
            .filter(|k| !active.contains(k))
            .copied()
            .collect();
        let mut m = self.row_iters.borrow_mut();
        let mut fps = self.row_fingerprints.borrow_mut();
        for k in stale {
            fps.remove(&k);
            if let Some(it) = m.remove(&k) {
                if self.store.iter_is_valid(&it) {
                    self.store.remove(&it);
                }
            }
        }
    }

    fn update_tree(&self, procs: &[&ProcessInfo]) {
        let by_pid: HashMap<i32, &ProcessInfo> = procs.iter().map(|&p| (p.pid, p)).collect();
        let new_keys: HashSet<i32> = by_pid.keys().copied().collect();
        let existing_keys: HashSet<i32> = self.row_iters.borrow().keys().copied().collect();

        if new_keys == existing_keys && !existing_keys.is_empty() {
            let m = self.row_iters.borrow();
            for p in procs {
                if let Some(it) = m.get(&p.pid) {
                    if self.store.iter_is_valid(it) {
                        self.write_row(it, p);
                    }
                }
            }
            return;
        }

        let mut children: HashMap<i32, Vec<&ProcessInfo>> = HashMap::new();
        let mut roots: Vec<&ProcessInfo> = Vec::new();
        for &p in procs {
            if by_pid.contains_key(&p.ppid) && p.ppid != p.pid {
                children.entry(p.ppid).or_default().push(p);
            } else {
                roots.push(p);
            }
        }
        roots.sort_by_key(|p| p.pid);

        self.store.clear();
        self.row_iters.borrow_mut().clear();
        self.row_fingerprints.borrow_mut().clear();
        let mut visited = HashSet::new();
        let mut stack: Vec<(&ProcessInfo, Option<gtk::TreeIter>)> =
            roots.into_iter().rev().map(|r| (r, None)).collect();
        while let Some((p, parent)) = stack.pop() {
            if !visited.insert(p.pid) {
                continue;
            }
            let it = self.store.append(parent.as_ref());
            self.write_row(&it, p);
            self.row_iters.borrow_mut().insert(p.pid, it);
            if let Some(ch) = children.get(&p.pid) {
                let mut sorted = ch.clone();
                sorted.sort_by_key(|c| c.pid);
                for c in sorted.into_iter().rev() {
                    stack.push((c, Some(it)));
                }
            }
        }
    }
}
