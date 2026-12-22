//! Run slow work (pkexec prompts, systemctl, journalctl) off the UI thread.

/// Run `work` on a helper thread and call `done` with its result on the GTK main thread.
#[allow(deprecated)]
pub fn run<T, W, D>(work: W, done: D)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    D: FnOnce(T) + 'static,
{
    let (tx, rx) = glib::MainContext::channel::<T>(glib::Priority::DEFAULT);
    let mut done = Some(done);
    rx.attach(None, move |value| {
        if let Some(d) = done.take() {
            d(value);
        }
        glib::ControlFlow::Break
    });
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
}
