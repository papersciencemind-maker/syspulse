//! Startup Apps tab (XDG autostart reader/toggler).

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::Command;
use std::rc::Rc;

use glib::Type;
use gtk::prelude::*;

use crate::core::startup::{
    is_session_part, list_startup_entries, set_startup_enabled, user_autostart_dir,
};
use crate::models::StartupEntry;
use crate::ui::confirm;

pub struct StartupTab {
    pub widget: gtk::Box,
}

impl StartupTab {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_border_width(8);

        let entries: Rc<RefCell<HashMap<String, StartupEntry>>> = Rc::new(RefCell::new(HashMap::new()));
        let status_label = gtk::Label::new(Some(""));
        status_label.set_xalign(0.0);
        status_label.style_context().add_class("dim-label");

        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search startup apps…"));
        search.set_width_chars(20);
        search.set_max_width_chars(36);
        toolbar.pack_start(&search, true, true, 0);

        let open_btn = gtk::Button::with_label("Open User Folder");
        let refresh_btn = gtk::Button::with_label("Refresh");
        for b in [&open_btn, &refresh_btn] {
            b.style_context().add_class("sp-btn");
        }
        toolbar.pack_end(&refresh_btn, false, false, 0);
        toolbar.pack_end(&open_btn, false, false, 0);
        root.pack_start(&toolbar, false, false, 0);

        let store = gtk::ListStore::new(&[
            Type::STRING, // 0 id
            Type::BOOL,   // 1 enabled
            Type::STRING, // 2 name
            Type::STRING, // 3 scope
            Type::STRING, // 4 command
            Type::STRING, // 5 comment
        ]);
        let tree = gtk::TreeView::with_model(&store);
        tree.set_headers_visible(true);

        let toggle = gtk::CellRendererToggle::new();
        let col_en = gtk::TreeViewColumn::new();
        col_en.set_title("Enabled");
        col_en.set_min_width(72);
        gtk::prelude::CellLayoutExt::pack_start(&col_en, &toggle, false);
        gtk::prelude::CellLayoutExt::add_attribute(&col_en, &toggle, "active", 1);
        tree.append_column(&col_en);

        for (title, col_id, min_w, expand) in [
            ("Name", 2, 200, false),
            ("Scope", 3, 80, false),
            ("Command", 4, 240, true),
            ("Description", 5, 180, true),
        ] {
            let r = gtk::CellRendererText::new();
            r.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let col = gtk::TreeViewColumn::new();
            col.set_title(title);
            col.set_resizable(true);
            col.set_expand(expand);
            col.set_min_width(min_w);
            col.set_sort_column_id(col_id);
            gtk::prelude::CellLayoutExt::pack_start(&col, &r, true);
            gtk::prelude::CellLayoutExt::add_attribute(&col, &r, "text", col_id);
            tree.append_column(&col);
        }

        let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        scroller.set_shadow_type(gtk::ShadowType::In);
        scroller.add(&tree);
        root.pack_start(&scroller, true, true, 0);
        root.pack_start(&status_label, false, false, 0);

        let populate = {
            let entries = Rc::clone(&entries);
            let store = store.clone();
            let search = search.clone();
            Rc::new(move || {
                let q = search.text().to_string().to_lowercase();
                store.clear();
                let map = entries.borrow();
                let mut list: Vec<&StartupEntry> = map.values().collect();
                list.sort_by_key(|a| a.name.to_lowercase());
                for e in list {
                    if !q.is_empty()
                        && !e.name.to_lowercase().contains(&q)
                        && !e.command.to_lowercase().contains(&q)
                        && !e.comment.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let iter = store.append();
                    store.set(
                        &iter,
                        &[
                            (0, &e.id),
                            (1, &e.enabled),
                            (2, &e.name),
                            (3, &e.scope),
                            (4, &e.command),
                            (5, &e.comment),
                        ],
                    );
                }
            })
        };

        let refresh = {
            let entries = Rc::clone(&entries);
            let populate = Rc::clone(&populate);
            let status_label = status_label.clone();
            Rc::new(move || {
                let mut list = list_startup_entries();
                let all = list.len();
                list.retain(|e| e.runs_here);
                let count = list.len();
                let skipped = match all - count {
                    0 => String::new(),
                    n => format!("; {n} for other desktops not shown"),
                };
                let mut map = entries.borrow_mut();
                map.clear();
                for e in list {
                    map.insert(e.id.clone(), e);
                }
                drop(map);
                populate();
                status_label.set_text(&format!(
                    "{count} startup entries{skipped} (saved safely to ~/.config/autostart)"
                ));
            })
        };

        {
            let populate = Rc::clone(&populate);
            search.connect_search_changed(move |_| populate());
        }
        {
            let refresh = Rc::clone(&refresh);
            refresh_btn.connect_clicked(move |_| refresh());
        }
        {
            let status_label = status_label.clone();
            open_btn.connect_clicked(move |_| {
                let dir = user_autostart_dir();
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = Command::new("xdg-open").arg(&dir).spawn() {
                    status_label.set_text(&format!("Failed to open folder: {e}"));
                }
            });
        }
        {
            let store = store.clone();
            let entries = Rc::clone(&entries);
            let refresh = Rc::clone(&refresh);
            let status_label = status_label.clone();
            toggle.connect_toggled(move |_, path| {
                if let Some(iter) = store.iter(&path) {
                    let id = store.value(&iter, 0).get::<String>().unwrap_or_default();
                    let cur = store.value(&iter, 1).get::<bool>().unwrap_or(false);
                    let entry = entries.borrow().get(&id).cloned();
                    if let Some(e) = entry {
                        if cur
                            && is_session_part(&e.id, &e.command)
                            && !confirm(
                                &status_label,
                                &format!("Disable \"{}\"?", e.name),
                                "It is part of the desktop session. Without it, things such as media keys, \
                                 power management, display settings or password prompts may stop working \
                                 after the next login.",
                            )
                        {
                            return;
                        }
                        match set_startup_enabled(&e, !cur) {
                            Ok(()) => {
                                status_label.set_text(&format!(
                                    "{} '{}'.",
                                    if !cur { "Enabled" } else { "Disabled" },
                                    e.name
                                ));
                                refresh();
                            }
                            Err(err) => status_label.set_text(&format!("Failed: {err}")),
                        }
                    }
                }
            });
        }

        refresh();
        Self { widget: root }
    }
}
