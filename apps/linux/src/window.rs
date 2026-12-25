//! The main window: a text area, playback controls, the voice, speed and pitch.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;

use adw::prelude::*;
use dengjen_app::{sentences, Sentence};
use dengjen_gtk::engine::{Engine, Voice};
use dengjen_gtk::playback::CommandSender;
use dengjen_gtk::reader::{Command, Event, ReadingId};
use dengjen_gtk::session::{react, Reaction, Session};
use dengjen_gtk::source::{from_clipboard, from_file, Change};
use dengjen_gtk::text::{char_offset, gtk_offset, readable, skip_target, start_index};
use dengjen_gtk::{playback, prosody, voices};
use gtk::{gio, glib};

const HIGHLIGHT: &str = "reading";
const PLAY_ICON: &str = "media-playback-start-symbolic";
const PAUSE_ICON: &str = "media-playback-pause-symbolic";
const OPEN_PATTERNS: [&str; 7] = [
    "*.txt",
    "*.text",
    "*.md",
    "*.markdown",
    "*.htm",
    "*.html",
    "*.xhtml",
];

/// The text being read, split when reading started.
struct Reading {
    session: Session,
    sentences: Vec<Sentence>,
    texts: Vec<String>,
    paused: bool,
}

struct Controls {
    voices: gtk::DropDown,
    speed: gtk::Scale,
    pitch: gtk::Scale,
    play: gtk::Button,
}

struct Ui {
    window: adw::ApplicationWindow,
    view: gtk::TextView,
    buffer: gtk::TextBuffer,
    controls: Controls,
    voice_keys: Vec<String>,
    toasts: adw::ToastOverlay,
    commands: CommandSender,
    saves: mpsc::Sender<Command>,
    reading: RefCell<Option<Reading>>,
    /// The id the last Play command carried; each Play takes the next one.
    last_reading: Cell<ReadingId>,
    /// The text the highlight offsets refer to.
    text: RefCell<String>,
}

/// Shows the window, building it on first activation. `runtime` is the outcome of starting
/// the speech runtime; on an error the window says so and cannot play or save. The window state
/// and the speech thread live until the window is destroyed.
pub fn present(app: &adw::Application, runtime: &Result<(), String>) {
    match app.active_window() {
        Some(window) => window.present(),
        None => keep_alive(build(app, runtime)).present(),
    }
}

/// Hands the only strong reference to the window's destroy handler, which releases it.
fn keep_alive(ui: Rc<Ui>) -> adw::ApplicationWindow {
    let window = ui.window.clone();
    let owner = RefCell::new(Some(ui));
    window.connect_destroy(move |_| drop(owner.take()));
    window
}

fn icon_button(icon: &str, label: &str, action: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_tooltip_text(Some(label));
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button.set_action_name(Some(action));
    button
}

fn slider(label: &str) -> (gtk::Label, gtk::Scale) {
    let scale = gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        prosody::SLIDER_MIN,
        prosody::SLIDER_MAX,
        10.0,
    );
    scale.set_value(0.0);
    scale.add_mark(0.0, gtk::PositionType::Bottom, None);
    scale.set_hexpand(true);
    let text = gtk::Label::with_mnemonic(label);
    text.set_mnemonic_widget(Some(&scale));
    scale.update_relation(&[gtk::accessible::Relation::LabelledBy(&[text.upcast_ref()])]);
    (text, scale)
}

fn text_view() -> (gtk::TextView, gtk::TextBuffer) {
    let buffer = gtk::TextBuffer::new(None);
    buffer.create_tag(
        Some(HIGHLIGHT),
        &[("background", &"#f6d32d"), ("foreground", &"#000000")],
    );
    let view = gtk::TextView::with_buffer(&buffer);
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    view.set_left_margin(12);
    view.set_right_margin(12);
    view.set_top_margin(12);
    view.set_bottom_margin(12);
    view.update_property(&[gtk::accessible::Property::Label("Text to read")]);
    (view, buffer)
}

/// The banner text, or `None` when the speech engine started and a voice is installed.
fn banner_text(
    runtime: &Result<(), String>,
    listed: &Result<Vec<String>, voices::UnreadableVoices>,
) -> Option<String> {
    match runtime {
        Err(error) => Some(format!("The speech engine could not start: {error}")),
        Ok(()) => voices::voices_banner(listed),
    }
}

fn content(view: &gtk::TextView, banner: Option<String>) -> adw::ToastOverlay {
    let scroller = gtk::ScrolledWindow::builder()
        .child(view)
        .vexpand(true)
        .build();
    let banner_widget = adw::Banner::new(banner.as_deref().unwrap_or_default());
    banner_widget.set_use_markup(false);
    banner_widget.set_revealed(banner.is_some());
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&banner_widget);
    column.append(&scroller);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&column));
    toasts
}

fn header() -> adw::HeaderBar {
    let header = adw::HeaderBar::new();
    header.pack_start(&icon_button(
        "document-open-symbolic",
        "Open a file",
        "win.open",
    ));
    header.pack_start(&icon_button(
        "edit-paste-symbolic",
        "Read the clipboard",
        "win.read-clipboard",
    ));
    header.pack_end(&icon_button(
        "document-save-symbolic",
        "Save as audio",
        "win.save",
    ));
    header
}

fn transport(play: &gtk::Button) -> gtk::Box {
    let transport = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    transport.set_halign(gtk::Align::Center);
    transport.append(&icon_button(
        "media-skip-backward-symbolic",
        "Previous sentence",
        "win.previous",
    ));
    transport.append(play);
    transport.append(&icon_button(
        "media-playback-stop-symbolic",
        "Stop",
        "win.stop",
    ));
    transport.append(&icon_button(
        "media-skip-forward-symbolic",
        "Next sentence",
        "win.next",
    ));
    transport
}

fn controls(voice_keys: &[String]) -> (Controls, gtk::Box) {
    let names: Vec<&str> = voice_keys.iter().map(String::as_str).collect();
    let voices = gtk::DropDown::from_strings(&names);
    voices.update_property(&[gtk::accessible::Property::Label("Voice")]);
    let (speed_label, speed) = slider("_Speed");
    let (pitch_label, pitch) = slider("_Pitch");
    let settings = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    settings.append(&voices);
    settings.append(&speed_label);
    settings.append(&speed);
    settings.append(&pitch_label);
    settings.append(&pitch);
    let play = icon_button(PLAY_ICON, "Play", "win.play-pause");
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    column.set_margin_top(6);
    column.set_margin_bottom(6);
    column.set_margin_start(6);
    column.set_margin_end(6);
    column.append(&transport(&play));
    column.append(&settings);
    (
        Controls {
            voices,
            speed,
            pitch,
            play,
        },
        column,
    )
}

/// The senders for reading and for saving, and the receiver both threads report to. Each
/// thread ends when its sender is dropped.
struct Speech {
    commands: CommandSender,
    saves: mpsc::Sender<Command>,
    events: async_channel::Receiver<Event>,
}

/// Starts the reading thread and the save worker, each with its own engine, so a save never
/// waits for reading or evicts the reading voice.
fn spawn_speech(voices_dir: PathBuf) -> Speech {
    let (commands, command_receiver) = playback::command_channel();
    let (saves, save_receiver) = mpsc::channel();
    let (events, event_receiver) = async_channel::unbounded();
    let save_events = events.clone();
    let save_dir = voices_dir.clone();
    std::thread::spawn(move || {
        playback::run(Engine::new(voices_dir), &command_receiver, &events);
    });
    std::thread::spawn(move || {
        playback::run_saves(Engine::new(save_dir), &save_receiver, &save_events);
    });
    Speech {
        commands,
        saves,
        events: event_receiver,
    }
}

fn build(app: &adw::Application, runtime: &Result<(), String>) -> Rc<Ui> {
    let voices_dir = voices::voices_dir();
    let listed = voices::list_voices_in(voices_dir.as_deref());
    let (view, buffer) = text_view();
    let toasts = content(&view, banner_text(runtime, &listed));
    let voice_keys = listed.unwrap_or_default();
    let (controls, control_bar) = controls(&voice_keys);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header());
    toolbar.add_bottom_bar(&control_bar);
    toolbar.set_content(Some(&toasts));
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Dengjen")
        .default_width(760)
        .default_height(540)
        .content(&toolbar)
        .build();
    let speech = spawn_speech(voices_dir.unwrap_or_default());
    let ui = Rc::new(Ui {
        window,
        view,
        buffer,
        controls,
        voice_keys,
        toasts,
        commands: speech.commands,
        saves: speech.saves,
        reading: RefCell::new(None),
        last_reading: Cell::new(ReadingId::default()),
        text: RefCell::new(String::new()),
    });
    add_actions(&ui, runtime.is_ok());
    connect_tuning(&ui);
    listen(&ui, speech.events);
    ui
}

/// Moving the speed or pitch slider retunes the reading in progress.
fn connect_tuning(ui: &Rc<Ui>) {
    for scale in [&ui.controls.speed, &ui.controls.pitch] {
        let weak = Rc::downgrade(ui);
        scale.connect_value_changed(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.tune();
            }
        });
    }
}

fn listen(ui: &Rc<Ui>, events: async_channel::Receiver<Event>) {
    let weak = Rc::downgrade(ui);
    glib::spawn_future_local(async move {
        while let Ok(event) = events.recv().await {
            match weak.upgrade() {
                Some(ui) => ui.on_event(event),
                None => break,
            }
        }
    });
}

type Handler = fn(&Rc<Ui>);

/// Adds the window actions; without a speech runtime, the ones that synthesize stay disabled.
fn add_actions(ui: &Rc<Ui>, can_speak: bool) {
    let actions: [(&str, Handler, bool); 7] = [
        ("open", Ui::open, true),
        ("save", Ui::save, can_speak),
        ("read-clipboard", Ui::read_clipboard, can_speak),
        ("play-pause", Ui::play_pause, can_speak),
        ("stop", |ui| ui.stop(), true),
        ("previous", |ui| ui.skip(-1), can_speak),
        ("next", |ui| ui.skip(1), can_speak),
    ];
    for (name, activate, enabled) in actions {
        let action = gio::SimpleAction::new(name, None);
        action.set_enabled(enabled);
        let weak = Rc::downgrade(ui);
        action.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                activate(&ui);
            }
        });
        ui.window.add_action(&action);
    }
}

impl Ui {
    fn toast(&self, message: &str) {
        let toast = adw::Toast::builder()
            .title(message)
            .use_markup(false)
            .build();
        self.toasts.add_toast(toast);
    }

    /// Tells whether the speech thread took `command`; if not, ends the reading and says so.
    fn send(&self, command: Command) -> bool {
        let sent = self.commands.send(command).is_ok();
        if !sent {
            self.finish();
            self.toast("The speech engine stopped. Restart the app.");
        }
        sent
    }

    /// The local path of a file dialog's choice. Says why when there is none, unless the user
    /// closed the dialog.
    fn chosen(&self, result: Result<gio::File, glib::Error>) -> Option<PathBuf> {
        match result {
            Ok(file) => {
                let path = file.path();
                if path.is_none() {
                    self.toast("Only files on this computer can be used.");
                }
                path
            }
            Err(error)
                if error.matches(gtk::DialogError::Dismissed)
                    || error.matches(gtk::DialogError::Cancelled) =>
            {
                None
            }
            Err(error) => {
                self.toast(&format!("Could not open the file chooser: {error}"));
                None
            }
        }
    }

    fn current_text(&self) -> String {
        let (start, end) = self.buffer.bounds();
        self.buffer.text(&start, &end, false).into()
    }

    fn voice(&self) -> Option<Voice> {
        let key = usize::try_from(self.controls.voices.selected())
            .ok()
            .and_then(|index| self.voice_keys.get(index));
        let Some(key) = key else {
            self.toast("Install a voice first.");
            return None;
        };
        Some(Voice {
            key: key.clone(),
            rate: prosody::engine_rate(self.controls.speed.value()),
            pitch: prosody::engine_pitch(self.controls.pitch.value()),
        })
    }

    fn set_playing(&self, playing: bool) {
        let (icon, label) = if playing {
            (PAUSE_ICON, "Pause")
        } else {
            (PLAY_ICON, "Play")
        };
        let play = &self.controls.play;
        play.set_icon_name(icon);
        play.set_tooltip_text(Some(label));
        play.update_property(&[gtk::accessible::Property::Label(label)]);
    }

    fn highlight(&self, sentence: Option<&Sentence>) {
        let (start, end) = self.buffer.bounds();
        self.buffer.remove_tag_by_name(HIGHLIGHT, &start, &end);
        let Some(sentence) = sentence else {
            return;
        };
        let text = self.text.borrow();
        let iter_at = |byte| {
            self.buffer
                .iter_at_offset(gtk_offset(char_offset(&text, byte)))
        };
        let mut from = iter_at(sentence.bytes.start);
        self.buffer
            .apply_tag_by_name(HIGHLIGHT, &from, &iter_at(sentence.bytes.end));
        self.buffer.place_cursor(&from);
        self.view.scroll_to_iter(&mut from, 0.1, false, 0.0, 0.0);
    }

    /// A new reading of the whole buffer as reading `id`, or `None` (after a toast) when it has
    /// no sentence.
    fn new_reading(&self, id: ReadingId) -> Option<Reading> {
        let text = self.current_text();
        let (found, texts) = readable(&text, sentences(&text));
        if found.is_empty() {
            self.toast("There is nothing to read.");
            return None;
        }
        *self.text.borrow_mut() = text;
        Some(Reading {
            session: Session::new(id),
            sentences: found,
            texts,
            paused: false,
        })
    }

    /// The id for the next Play command.
    fn next_reading(&self) -> ReadingId {
        let id = self.last_reading.get().next();
        self.last_reading.set(id);
        id
    }

    /// Reads from sentence `index` of the current reading, or starts a new reading from the
    /// caret. Every Play carries a new reading id, so events of the reading it replaces are
    /// ignored.
    fn play_from(&self, index: Option<usize>) {
        let Some(voice) = self.voice() else {
            return;
        };
        let id = self.next_reading();
        let Some((sentences, start)) = self.begin(id, index) else {
            return;
        };
        let sent = self.send(Command::Play {
            reading: id,
            sentences,
            start,
            voice,
        });
        if sent {
            self.view.set_editable(false);
            self.set_playing(true);
        }
    }

    /// Makes `id` the reading in progress: the current reading continues when `index` is given,
    /// otherwise a new reading starts. Returns its sentence texts and start sentence, or `None`
    /// when there is nothing to read.
    fn begin(&self, id: ReadingId, index: Option<usize>) -> Option<(Vec<String>, usize)> {
        let mut slot = self.reading.borrow_mut();
        if index.is_none() || slot.is_none() {
            *slot = Some(self.new_reading(id)?);
        }
        let reading = slot.as_mut()?;
        let start = index.unwrap_or_else(|| self.caret_sentence(&reading.sentences));
        reading.session.restart(id, start);
        reading.paused = false;
        Some((reading.texts.clone(), start))
    }

    /// The first sentence that ends after the caret.
    fn caret_sentence(&self, sentences: &[Sentence]) -> usize {
        let caret = usize::try_from(self.buffer.cursor_position()).unwrap_or(0);
        start_index(&self.text.borrow(), sentences, caret)
    }

    fn tune(&self) {
        if self.reading.borrow().is_some() {
            self.send(Command::Tune {
                rate: prosody::engine_rate(self.controls.speed.value()),
                pitch: prosody::engine_pitch(self.controls.pitch.value()),
            });
        }
    }

    fn play_pause(self: &Rc<Self>) {
        let paused = self.reading.borrow_mut().as_mut().map(|reading| {
            reading.paused = !reading.paused;
            reading.paused
        });
        let Some(paused) = paused else {
            self.play_from(None);
            return;
        };
        let command = if paused {
            Command::Pause
        } else {
            Command::Resume
        };
        if self.send(command) {
            self.set_playing(!paused);
        }
    }

    /// Previous and Next: nothing happens with no reading, or past the last sentence.
    fn skip(&self, delta: isize) {
        let target = self.reading.borrow().as_ref().and_then(|reading| {
            skip_target(reading.session.current(), delta, reading.sentences.len())
        });
        if let Some(target) = target {
            self.play_from(Some(target));
        }
    }

    fn finish(&self) {
        *self.reading.borrow_mut() = None;
        self.highlight(None);
        self.view.set_editable(true);
        self.set_playing(false);
    }

    fn stop(&self) {
        if self.reading.borrow().is_some() {
            self.send(Command::Stop);
            self.finish();
        }
    }

    fn highlight_sentence(&self, index: usize) {
        let sentence = self
            .reading
            .borrow()
            .as_ref()
            .and_then(|reading| reading.sentences.get(index).cloned());
        self.highlight(sentence.as_ref());
    }

    fn on_event(&self, event: Event) {
        let reaction = react(
            self.reading
                .borrow_mut()
                .as_mut()
                .map(|reading| &mut reading.session),
            event,
        );
        match reaction {
            Reaction::Ignore => {}
            Reaction::Highlight(index) => self.highlight_sentence(index),
            Reaction::End => self.finish(),
            Reaction::Toast(message) => self.toast(&message),
            Reaction::Fail(error) => {
                self.finish();
                self.toast(&error);
            }
        }
    }

    fn set_text(&self, text: &str) {
        self.stop();
        self.buffer.set_text(text);
        self.buffer.place_cursor(&self.buffer.start_iter());
    }

    fn apply(&self, change: Change) {
        match change {
            Change::Show(text) => self.set_text(&text),
            Change::ShowAndRead(text) => {
                self.set_text(&text);
                self.play_from(None);
            }
            Change::Toast(message) => self.toast(&message),
        }
    }

    fn open(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Text, Markdown and HTML"));
        OPEN_PATTERNS
            .iter()
            .for_each(|pattern| filter.add_pattern(pattern));
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Open a file to read")
            .filters(&filters)
            .default_filter(&filter)
            .build();
        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if let Some(path) = ui.chosen(result) {
                ui.apply(from_file(&path));
            }
        });
    }

    fn save(self: &Rc<Self>) {
        let text = self.current_text();
        if sentences(&text).is_empty() {
            self.toast("There is nothing to save.");
            return;
        }
        let Some(voice) = self.voice() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save as audio")
            .initial_name("dengjen.wav")
            .build();
        let weak = Rc::downgrade(self);
        dialog.save(Some(&self.window), gio::Cancellable::NONE, move |result| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if let Some(path) = ui.chosen(result) {
                ui.toast("Saving…");
                if ui.saves.send(Command::Save { text, voice, path }).is_err() {
                    ui.toast("Saving stopped working. Restart the app.");
                }
            }
        });
    }

    fn read_clipboard(self: &Rc<Self>) {
        let clipboard = self.view.clipboard();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let text = clipboard.read_text_future().await;
            if let Some(ui) = weak.upgrade() {
                ui.apply(from_clipboard(text.map(|text| text.map(String::from))));
            }
        });
    }
}
