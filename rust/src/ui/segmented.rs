//! A segmented control: a few choices side by side, exactly one chosen (the MacMint look).
//!
//! Used instead of a combo box, whose pop-up menu can turn into scroll arrows near the screen edge.
//! Built from toggle buttons rather than radio buttons drawn as buttons, which GTK keeps redrawing.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

type Listener = Box<dyn Fn(&str)>;

#[derive(Clone)]
pub struct Segmented {
    pub widget: gtk::Box,
    current: Rc<RefCell<String>>,
    listeners: Rc<RefCell<Vec<Listener>>>,
}

impl Segmented {
    /// `options` are `(id, label)`; an unknown `active` id falls back to the first one.
    pub fn new(options: &[(&str, &str)], active: &str) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        widget.style_context().add_class("linked");
        widget.set_valign(gtk::Align::Center);

        let chosen = options
            .iter()
            .find(|(id, _)| *id == active)
            .or_else(|| options.first())
            .map(|(id, _)| id.to_string())
            .unwrap_or_default();
        let current = Rc::new(RefCell::new(chosen.clone()));
        let listeners: Rc<RefCell<Vec<Listener>>> = Rc::new(RefCell::new(Vec::new()));

        let buttons: Rc<Vec<(String, gtk::ToggleButton)>> = Rc::new(
            options
                .iter()
                .map(|(id, label)| {
                    let b = gtk::ToggleButton::with_label(label);
                    b.style_context().add_class("sp-seg");
                    b.set_active(*id == chosen);
                    widget.pack_start(&b, false, false, 0);
                    (id.to_string(), b)
                })
                .collect(),
        );

        for (id, button) in buttons.iter() {
            let id = id.clone();
            let current = Rc::clone(&current);
            let listeners = Rc::clone(&listeners);
            // Weak, so the buttons do not keep themselves alive through their own handlers.
            let buttons = Rc::downgrade(&buttons);
            let owner = widget.downgrade();
            button.connect_toggled(move |b| {
                let is_current = *current.borrow() == id;
                if !b.is_active() {
                    if is_current {
                        b.set_active(true); // clicking the chosen one again keeps it chosen
                    }
                    return;
                }
                if is_current || owner.upgrade().is_none() {
                    return;
                }
                *current.borrow_mut() = id.clone();
                if let Some(all) = buttons.upgrade() {
                    for (other_id, other) in all.iter() {
                        if *other_id != id {
                            other.set_active(false);
                        }
                    }
                }
                for f in listeners.borrow().iter() {
                    f(&id);
                }
            });
        }
        // The group lives as long as the widget does.
        let keep = Rc::clone(&buttons);
        widget.connect_destroy(move |_| {
            let _ = &keep;
        });

        Self { widget, current, listeners }
    }

    pub fn active(&self) -> String {
        self.current.borrow().clone()
    }

    pub fn connect_changed(&self, f: impl Fn(&str) + 'static) {
        self.listeners.borrow_mut().push(Box::new(f));
    }
}
