//! Services tab (systemd list, filter, start/stop/restart, journalctl logs).

use std::cell::RefCell;
use std::rc::Rc;

use glib::Type;
use gtk::prelude::*;

use crate::core::bg;
use crate::core::services::{control_service, list_services, service_logs};
use crate::models::ServiceInfo;

pub struct ServicesTab {
    pub widget: gtk::Box,
}

impl ServicesTab {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_border_width(8);

        let services: Rc<RefCell<Vec<ServiceInfo>>> = Rc::new(RefCell::new(Vec::new()));
        let status_label = gtk::Label::new(Some(""));
        status_label.set_xalign(0.0);
        status_label.style_context().add_class("dim-label");

        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("Search services…"));
        search.set_width_chars(18);
        search.set_max_width_chars(34);
        toolbar.pack_start(&search, true, true, 0);

        let scope_combo = gtk::ComboBoxText::new();
        scope_combo.append(Some("system"), "System");
        scope_combo.append(Some("user"), "User");
        scope_combo.set_active_id(Some("system"));
        toolbar.pack_start(&scope_combo, false, false, 0);

        let state_combo = gtk::ComboBoxText::new();
        for (id, label) in [
            ("all", "All"),
            ("active", "Active"),
            ("inactive", "Inactive"),
            ("failed", "Failed"),
        ] {
            state_combo.append(Some(id), label);
        }
        state_combo.set_active_id(Some("all"));
        toolbar.pack_start(&state_combo, false, false, 0);

        let refresh_btn = gtk::Button::with_label("Refresh");
        toolbar.pack_end(&refresh_btn, false, false, 0);
        root.pack_start(&toolbar, false, false, 0);

        let store = gtk::ListStore::new(&[
            Type::STRING, // 0 unit
            Type::STRING, // 1 active
            Type::STRING, // 2 sub
            Type::STRING, // 3 load
            Type::STRING, // 4 desc
        ]);
        let tree = gtk::TreeView::with_model(&store);
        tree.set_headers_visible(true);

        for (title, col_id, min_w, expand) in [
            ("Unit", 0, 240, false),
            ("Active", 1, 84, false),
            ("Sub", 2, 90, false),
            ("Load", 3, 80, false),
            ("Description", 4, 240, true),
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

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        actions.pack_start(&status_label, true, true, 0);
        let btn_logs = gtk::Button::with_label("Logs…");
        let btn_start = gtk::Button::with_label("Start");
        let btn_stop = gtk::Button::with_label("Stop");
        let btn_restart = gtk::Button::with_label("Restart");
        for b in [&btn_logs, &btn_start, &btn_stop, &btn_restart] {
            b.set_sensitive(false);
            actions.pack_end(b, false, false, 0);
        }
        root.pack_start(&actions, false, false, 0);

        let populate = {
            let services = Rc::clone(&services);
            let store = store.clone();
            let search = search.clone();
            let state_combo = state_combo.clone();
            Rc::new(move || {
                let q = search.text().to_string().to_lowercase();
                let st = state_combo
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "all".into());
                store.clear();
                for s in services.borrow().iter() {
                    if st != "all" && s.active != st {
                        continue;
                    }
                    if !q.is_empty()
                        && !s.unit.to_lowercase().contains(&q)
                        && !s.description.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let it = store.append();
                    store.set(
                        &it,
                        &[
                            (0, &s.unit),
                            (1, &s.active),
                            (2, &s.sub),
                            (3, &s.load),
                            (4, &s.description),
                        ],
                    );
                }
            })
        };

        let refresh = {
            let services = Rc::clone(&services);
            let populate = Rc::clone(&populate);
            let scope_combo = scope_combo.clone();
            let status_label = status_label.clone();
            Rc::new(move || {
                let scope = scope_combo
                    .active_id()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "system".into());
                status_label.set_text("Loading services…");
                let services = Rc::clone(&services);
                let populate = Rc::clone(&populate);
                let status_label = status_label.clone();
                let sc = scope.clone();
                bg::run(move || list_services(&sc), move |r| match r {
                    Ok(list) => {
                        let count = list.len();
                        *services.borrow_mut() = list;
                        populate();
                        status_label.set_text(&format!("{count} {scope} services"));
                    }
                    Err(e) => {
                        services.borrow_mut().clear();
                        populate();
                        status_label.set_text(&e);
                    }
                });
            })
        };

        {
            let b_logs = btn_logs.clone();
            let b_start = btn_start.clone();
            let b_stop = btn_stop.clone();
            let b_restart = btn_restart.clone();
            tree.selection().connect_changed(move |sel| {
                let en = sel.selected().is_some();
                for b in [&b_logs, &b_start, &b_stop, &b_restart] {
                    b.set_sensitive(en);
                }
            });
        }
        {
            let p = Rc::clone(&populate);
            search.connect_search_changed(move |_| p());
        }
        {
            let p = Rc::clone(&populate);
            state_combo.connect_changed(move |_| p());
        }
        {
            let r = Rc::clone(&refresh);
            scope_combo.connect_changed(move |_| r());
        }
        {
            let r = Rc::clone(&refresh);
            refresh_btn.connect_clicked(move |_| r());
        }

        for (btn, act) in [
            (&btn_start, "start"),
            (&btn_stop, "stop"),
            (&btn_restart, "restart"),
        ] {
            let tree = tree.clone();
            let scope_combo = scope_combo.clone();
            let refresh = Rc::clone(&refresh);
            let status_label = status_label.clone();
            let action = act.to_string();
            btn.connect_clicked(move |_| {
                if let Some((model, iter)) = tree.selection().selected() {
                    let unit = model.value(&iter, 0).get::<String>().unwrap_or_default();
                    let scope = scope_combo
                        .active_id()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "system".into());
                    status_label.set_text(&format!("{action} {unit}… (an authorization prompt may be open)"));
                    let status_label = status_label.clone();
                    let refresh = Rc::clone(&refresh);
                    let action = action.clone();
                    let (u2, a2) = (unit.clone(), action.clone());
                    bg::run(move || control_service(&u2, &a2, &scope), move |r| match r {
                        Ok(()) => {
                            status_label.set_text(&format!("{action} succeeded: {unit}"));
                            refresh();
                        }
                        Err(e) => status_label.set_text(&format!("Failed ({action} {unit}): {e}")),
                    });
                }
            });
        }

        {
            let tree = tree.clone();
            let scope_combo = scope_combo.clone();
            let root_ref = root.clone();
            btn_logs.connect_clicked(move |_| {
                if let Some((model, iter)) = tree.selection().selected() {
                    let unit = model.value(&iter, 0).get::<String>().unwrap_or_default();
                    let scope = scope_combo
                        .active_id()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "system".into());
                    let root_ref = root_ref.clone();
                    let u2 = unit.clone();
                    bg::run(move || service_logs(&u2, &scope, 30), move |logs| {
                        let parent = root_ref
                            .toplevel()
                            .and_then(|w| w.downcast::<gtk::Window>().ok());
                        let dialog = gtk::Dialog::with_buttons(
                            Some(&format!("Logs — {unit}")),
                            parent.as_ref(),
                            gtk::DialogFlags::MODAL,
                            &[("Close", gtk::ResponseType::Close)],
                        );
                        dialog.set_default_size(720, 420);
                        let tv = gtk::TextView::new();
                        tv.set_editable(false);
                        tv.set_monospace(true);
                        tv.buffer().unwrap().set_text(&logs);
                        let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
                        sc.set_border_width(8);
                        sc.add(&tv);
                        dialog.content_area().pack_start(&sc, true, true, 0);
                        dialog.show_all();
                        dialog.run();
                        dialog.close();
                    });
                }
            });
        }

        refresh();
        Self { widget: root }
    }
}
