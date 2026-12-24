pub mod charts;
pub mod details_tab;
pub mod main_window;
pub mod performance_tab;
pub mod processes_tab;
pub mod segmented;
pub mod services_tab;
pub mod startup_tab;
pub mod theme;

use gtk::prelude::*;

/// Ask a yes / no question over `near`'s window before doing something that is hard to undo.
pub fn confirm(near: &impl IsA<gtk::Widget>, question: &str, detail: &str) -> bool {
    let parent = near.toplevel().and_then(|w| w.downcast::<gtk::Window>().ok());
    let dlg = gtk::MessageDialog::new(
        parent.as_ref(),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Warning,
        gtk::ButtonsType::YesNo,
        question,
    );
    if !detail.is_empty() {
        dlg.set_secondary_text(Some(detail));
    }
    let answer = dlg.run();
    dlg.close();
    answer == gtk::ResponseType::Yes
}
