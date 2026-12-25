//! The Dengjen app for Linux: paste or open text, hear it read aloud sentence by sentence,
//! and save it as a WAV file.
#![forbid(unsafe_code)]

mod window;

use adw::prelude::*;
use gtk::glib;

const APP_ID: &str = "io.github.zirekhq.Dengjen";

const SHORTCUTS: [(&str, &str); 7] = [
    ("win.open", "<Ctrl>o"),
    ("win.save", "<Ctrl>s"),
    ("win.read-clipboard", "<Ctrl><Shift>v"),
    ("win.play-pause", "F5"),
    ("win.stop", "Escape"),
    ("win.previous", "<Alt>Left"),
    ("win.next", "<Alt>Right"),
];

fn main() -> glib::ExitCode {
    let runtime = dengjen_gtk::engine::start_runtime().map_err(|error| error.to_string());
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(move |app| window::present(app, &runtime));
    for (action, accel) in SHORTCUTS {
        app.set_accels_for_action(action, &[accel]);
    }
    app.run()
}
