// The save worker, the silent output and the playing-clip mark. Saving runs beside reading and
// needs no audio device.
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use dengjen_gtk::engine::{Clip, EngineError, Voice};
use dengjen_gtk::playback::{
    command_channel, read, run_saves, Background, CommandReceiver, CommandSender, Inbox, Marker,
    Silent,
};
use dengjen_gtk::reader::{Command, Event, Output, Reader, ReadingId, Synth};

/// Longer than speech may keep a waiting command waiting.
const TIMEOUT: Duration = Duration::from_secs(1);

/// How long a gated sentence waits for its gate.
const GATE_TIMEOUT: Duration = Duration::from_secs(3);
/// Far longer than `TIMEOUT`, so a wait that returns within `TIMEOUT` did not wait for a check.
const SLOW_POLL: Duration = Duration::from_secs(10);
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, SampleRate, Source};

/// Records each save and fails the ones whose path is in `failing`.
#[derive(Default)]
struct FakeSynth {
    saved: Vec<(String, PathBuf)>,
    failing: Option<PathBuf>,
}

impl Synth for FakeSynth {
    fn speak(&mut self, _voice: &Voice, _text: &str) -> Result<Clip, EngineError> {
        Err(EngineError::Other(
            "the save worker must not speak".to_owned(),
        ))
    }

    fn save(&mut self, _voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        if self.failing.as_deref() == Some(path) {
            return Err(EngineError::Other("disk full".to_owned()));
        }
        self.saved.push((text.to_owned(), path.to_owned()));
        Ok(())
    }
}

fn voice() -> Voice {
    Voice {
        key: "ku_TR-berfin_renas-medium".to_owned(),
        rate: None,
        pitch: None,
    }
}

fn save(text: &str, path: &str) -> Command {
    Command::Save {
        text: text.to_owned(),
        voice: voice(),
        path: PathBuf::from(path),
    }
}

/// Runs the worker over `commands` until the channel closes and returns every event it sent.
fn run(synth: &mut FakeSynth, commands: Vec<Command>) -> Vec<Event> {
    let (sender, receiver) = mpsc::channel();
    commands
        .into_iter()
        .for_each(|command| sender.send(command).expect("receiver is alive"));
    drop(sender);
    let (events, event_receiver) = async_channel::unbounded();
    run_saves(synth, &receiver, &events);
    std::iter::from_fn(|| event_receiver.try_recv().ok()).collect()
}

impl Synth for &mut FakeSynth {
    fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        (**self).speak(voice, text)
    }

    fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        (**self).save(voice, text, path)
    }
}

#[test]
fn the_save_worker_saves_without_an_audio_device() {
    let mut synth = FakeSynth::default();
    let events = run(&mut synth, vec![save("Spas.", "/out/a.wav")]);
    assert_eq!(events, [Event::Saved(PathBuf::from("/out/a.wav"))]);
    assert_eq!(
        synth.saved,
        [("Spas.".to_owned(), PathBuf::from("/out/a.wav"))]
    );
}

#[test]
fn the_save_worker_reports_each_save_in_order() {
    let mut synth = FakeSynth {
        failing: Some(PathBuf::from("/out/b.wav")),
        ..FakeSynth::default()
    };
    let events = run(
        &mut synth,
        vec![
            save("Yek.", "/out/a.wav"),
            save("Du.", "/out/b.wav"),
            save("Sê.", "/out/c.wav"),
        ],
    );
    assert_eq!(
        events,
        [
            Event::Saved(PathBuf::from("/out/a.wav")),
            Event::SaveFailed("Could not save /out/b.wav: disk full".to_owned()),
            Event::Saved(PathBuf::from("/out/c.wav")),
        ]
    );
}

#[test]
fn the_save_worker_ends_when_the_window_drops_its_sender() {
    let mut synth = FakeSynth::default();
    assert!(run(&mut synth, Vec::new()).is_empty());
    assert!(synth.saved.is_empty());
}

#[test]
fn the_save_worker_stops_once_the_window_is_gone() {
    let mut synth = FakeSynth::default();
    let (sender, receiver) = mpsc::channel();
    sender
        .send(save("Spas.", "/out/a.wav"))
        .expect("receiver is alive");
    let (events, event_receiver) = async_channel::unbounded();
    drop(event_receiver);
    run_saves(&mut synth, &receiver, &events);
    assert_eq!(synth.saved.len(), 1, "the save runs, then the worker stops");
    drop(sender);
}

/// Reports each text it begins, speaks it only once `gate` lets it through, and reports each
/// text it spoke. A gate still shut after `GATE_TIMEOUT` fails the speech, so a broken test
/// fails instead of hanging.
struct GatedSynth {
    begun: mpsc::Sender<String>,
    gate: mpsc::Receiver<()>,
    spoken: mpsc::Sender<String>,
}

impl Synth for GatedSynth {
    fn speak(&mut self, _voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        let closed = || EngineError::Other("the test is gone".to_owned());
        self.begun.send(text.to_owned()).map_err(|_| closed())?;
        self.gate.recv_timeout(GATE_TIMEOUT).map_err(|_| closed())?;
        self.spoken.send(text.to_owned()).map_err(|_| closed())?;
        Ok(clip_for(text))
    }

    fn save(&mut self, _voice: &Voice, _text: &str, _path: &Path) -> Result<(), EngineError> {
        Ok(())
    }
}

/// A clip whose length tells which text it was made from.
fn clip_for(text: &str) -> Clip {
    Clip {
        sample_rate: 22_050,
        channels: 1,
        samples: vec![0; text.len()],
    }
}

struct Worker {
    synth: Background,
    begun: mpsc::Receiver<String>,
    gate: mpsc::Sender<()>,
    spoken: mpsc::Receiver<String>,
    commands: CommandSender,
    receiver: CommandReceiver,
}

fn worker() -> Worker {
    worker_polling(Duration::from_millis(30))
}

/// A worker whose waits check it only every `poll`, so a prompt return shows a command woke them.
fn worker_polling(poll: Duration) -> Worker {
    let (begun_sender, begun) = mpsc::channel();
    let (gate, gate_receiver) = mpsc::channel();
    let (spoken_sender, spoken) = mpsc::channel();
    let (commands, receiver) = command_channel();
    let synth = Background::spawn_polling(
        GatedSynth {
            begun: begun_sender,
            gate: gate_receiver,
            spoken: spoken_sender,
        },
        receiver.pending(),
        poll,
    );
    Worker {
        synth,
        begun,
        gate,
        spoken,
        commands,
        receiver,
    }
}

impl Worker {
    /// A command arrives for the reading thread and waits there.
    fn command_waits(&self) {
        self.commands
            .send(Command::Stop)
            .expect("receiver is alive");
    }

    /// The reading thread takes the waiting command.
    fn take_command(&self) {
        let command = self.receiver.recv_timeout(TIMEOUT);
        assert_eq!(command, Ok(Command::Stop));
    }

    fn open_gate(&self) {
        self.gate.send(()).expect("the synth is alive");
    }

    /// The worker has begun making `text`.
    fn begins(&self, text: &str) {
        assert_eq!(self.begun.recv_timeout(TIMEOUT), Ok(text.to_owned()));
    }
}

// the channel counts commands sent and not yet taken
#[test]
fn the_command_channel_counts_waiting_commands() {
    let (commands, receiver) = command_channel();
    let pending = receiver.pending();
    assert!(!pending.any());
    commands.send(Command::Pause).expect("receiver is alive");
    commands.send(Command::Resume).expect("receiver is alive");
    assert!(pending.any());
    assert_eq!(receiver.recv_timeout(TIMEOUT), Ok(Command::Pause));
    assert!(pending.any());
    assert_eq!(receiver.recv_timeout(TIMEOUT), Ok(Command::Resume));
    assert!(!pending.any());
}

// speech is made on the worker thread
#[test]
fn the_background_synth_returns_the_clip_the_worker_made() {
    let mut worker = worker();
    worker.open_gate();
    let clip = worker.synth.speak(&voice(), "Spas.");
    assert_eq!(clip.ok(), Some(clip_for("Spas.")));
}

#[test]
fn waiting_for_speech_gives_way_to_a_waiting_command() {
    let mut worker = worker();
    worker.command_waits();
    let start = Instant::now();
    let result = worker.synth.speak(&voice(), "Spas.");
    assert!(
        matches!(result, Err(EngineError::Interrupted)),
        "{result:?}"
    );
    assert!(start.elapsed() < TIMEOUT);
}

// the sentence that gave way is not made twice
#[test]
fn an_interrupted_sentence_is_picked_up_when_asked_for_again() {
    let mut worker = worker();
    worker.command_waits();
    let interrupted = worker.synth.speak(&voice(), "Spas.");
    assert!(matches!(interrupted, Err(EngineError::Interrupted)));
    worker.take_command();
    worker.open_gate();
    let clip = worker.synth.speak(&voice(), "Spas.");
    assert_eq!(clip.ok(), Some(clip_for("Spas.")));
    assert_eq!(worker.spoken.try_iter().collect::<Vec<_>>(), ["Spas."]);
}

// after giving way, a different sentence drops the old clip
#[test]
fn a_different_sentence_after_an_interruption_drops_the_old_clip() {
    let mut worker = worker();
    worker.command_waits();
    let interrupted = worker.synth.speak(&voice(), "Yek.");
    assert!(matches!(interrupted, Err(EngineError::Interrupted)));
    worker.begins("Yek.");
    worker.take_command();
    worker.open_gate();
    worker.open_gate();
    let clip = worker.synth.speak(&voice(), "Du û sê.");
    assert_eq!(clip.ok(), Some(clip_for("Du û sê.")));
    assert_eq!(
        worker.spoken.try_iter().collect::<Vec<_>>(),
        ["Yek.", "Du û sê."]
    );
}

// a sentence replaced before the worker starts it is never made
#[test]
fn a_replaced_sentence_is_skipped_before_it_starts() {
    let mut worker = worker();
    worker.command_waits();
    let first = worker.synth.speak(&voice(), "Yek.");
    assert!(matches!(first, Err(EngineError::Interrupted)));
    worker.begins("Yek.");
    let second = worker.synth.speak(&voice(), "Du.");
    assert!(matches!(second, Err(EngineError::Interrupted)));
    let third = worker.synth.speak(&voice(), "Sê û çar.");
    assert!(matches!(third, Err(EngineError::Interrupted)));
    worker.take_command();
    worker.open_gate();
    worker.open_gate();
    let clip = worker.synth.speak(&voice(), "Sê û çar.");
    assert_eq!(clip.ok(), Some(clip_for("Sê û çar.")));
    assert_eq!(
        worker.spoken.try_iter().collect::<Vec<_>>(),
        ["Yek.", "Sê û çar."]
    );
}

/// The time `speak` takes to give way when a command is sent `delay` after it starts waiting.
fn give_way_time(worker: Worker, delay: Duration) -> Duration {
    let Worker {
        mut synth,
        begun: _begun,
        gate: _shut_gate,
        commands,
        receiver: _receiver,
        ..
    } = worker;
    let speaking = thread::spawn(move || {
        let result = synth.speak(&voice(), "Spas.");
        (result, Instant::now())
    });
    thread::sleep(delay);
    let sent = Instant::now();
    commands.send(Command::Stop).expect("receiver is alive");
    let (result, ended) = speaking.join().expect("speak returns");
    assert!(
        matches!(result, Err(EngineError::Interrupted)),
        "{result:?}"
    );
    ended.saturating_duration_since(sent)
}

// A command sent while speech waits ends the wait at
// once, not at the wait's next check
#[test]
fn a_command_sent_while_speech_waits_interrupts_it_at_once() {
    let waited = give_way_time(worker_polling(SLOW_POLL), Duration::from_millis(100));
    assert!(waited < TIMEOUT, "speech gave way after {waited:?}");
}

// a command already waiting interrupts before any wait
#[test]
fn a_waiting_command_interrupts_before_the_first_check() {
    let mut worker = worker_polling(SLOW_POLL);
    worker.command_waits();
    let start = Instant::now();
    let result = worker.synth.speak(&voice(), "Spas.");
    assert!(
        matches!(result, Err(EngineError::Interrupted)),
        "{result:?}"
    );
    assert!(start.elapsed() < TIMEOUT, "took {:?}", start.elapsed());
}

/// Fails every job by ending the worker thread.
struct PanickingSynth;

impl Synth for PanickingSynth {
    fn speak(&mut self, _voice: &Voice, _text: &str) -> Result<Clip, EngineError> {
        panic!("the synth broke")
    }

    fn save(&mut self, _voice: &Voice, _text: &str, _path: &Path) -> Result<(), EngineError> {
        panic!("the synth broke")
    }
}

#[test]
fn a_panicking_save_is_reported_and_the_save_worker_lives_on() {
    let (sender, receiver) = mpsc::channel();
    [save("Yek.", "/out/a.wav"), save("Du.", "/out/b.wav")]
        .into_iter()
        .for_each(|command| sender.send(command).expect("receiver is alive"));
    drop(sender);
    let (events, event_receiver) = async_channel::unbounded();
    run_saves(PanickingSynth, &receiver, &events);
    let events: Vec<Event> = std::iter::from_fn(|| event_receiver.try_recv().ok()).collect();
    assert_eq!(
        events,
        ["a", "b"].map(|name| Event::SaveFailed(format!(
            "Could not save /out/{name}.wav: saving stopped unexpectedly"
        )))
    );
}

// a worker that stopped fails the speech instead of waiting forever
#[test]
fn a_stopped_worker_fails_the_speech() {
    let (_commands, receiver) = command_channel();
    let mut synth = Background::spawn(PanickingSynth, receiver.pending());
    assert!(matches!(
        synth.speak(&voice(), "Spas."),
        Err(EngineError::WorkerStopped)
    ));
    assert!(matches!(
        synth.speak(&voice(), "Baş."),
        Err(EngineError::WorkerStopped)
    ));
}

// Stop ends the reading while its sentence is still
// being made
#[test]
fn stop_ends_the_reading_while_a_sentence_is_being_made() {
    let Worker {
        synth,
        begun: _begun,
        gate: _shut_gate,
        commands,
        receiver,
        ..
    } = worker();
    let (events, event_receiver) = async_channel::unbounded();
    let reader = thread::spawn(move || read(&mut Reader::new(synth, Silent), &receiver, &events));
    commands
        .send(Command::Play {
            reading: ReadingId(1),
            sentences: vec!["Spas.".to_owned()],
            start: 0,
            voice: voice(),
        })
        .expect("reader is alive");
    thread::sleep(Duration::from_millis(200));
    let start = Instant::now();
    commands.send(Command::Stop).expect("reader is alive");
    let event = event_receiver.recv_blocking();
    assert_eq!(
        event,
        Ok(Event::Finished {
            reading: ReadingId(1)
        })
    );
    assert!(
        start.elapsed() < TIMEOUT,
        "Stop waited {:?}",
        start.elapsed()
    );
    drop(commands);
    reader.join().expect("the reader returns");
}

#[test]
fn the_silent_output_holds_nothing_and_plays_nothing() {
    let output = Silent;
    output.play();
    output.pause();
    output.clear();
    assert_eq!(output.len(), 0);
    assert!(output.is_empty());
    assert_eq!(output.playing(), None);
}

fn buffer(channels: u16, samples: Vec<f32>) -> SamplesBuffer {
    SamplesBuffer::new(
        ChannelCount::new(channels).unwrap(),
        SampleRate::new(22_050).unwrap(),
        samples,
    )
}

#[test]
fn a_marked_clip_marks_its_sentence_when_its_first_sample_plays() {
    let marker = Marker::default();
    let mut clip = marker.wrap(0, 3, buffer(1, vec![0.25, -0.5]));
    assert_eq!(marker.current(), None);
    assert_eq!(clip.next(), Some(0.25));
    assert_eq!(marker.current(), Some((0, 3)));
    assert_eq!(clip.next(), Some(-0.5));
    assert_eq!(clip.next(), None);
    assert_eq!(marker.current(), Some((0, 3)));
}

#[test]
fn a_queued_clip_does_not_move_the_mark_before_it_plays() {
    let marker = Marker::default();
    let mut first = marker.wrap(0, 1, buffer(1, vec![0.1]));
    let mut second = marker.wrap(0, 2, buffer(1, vec![0.2]));
    first.next();
    assert_eq!(marker.current(), Some((0, 1)));
    second.next();
    assert_eq!(marker.current(), Some((0, 2)));
}

#[test]
fn a_clip_marks_the_generation_it_was_queued_in() {
    let marker = Marker::default();
    let mut clip = marker.wrap(7, 0, buffer(1, vec![0.1]));
    clip.next();
    assert_eq!(marker.current(), Some((7, 0)));
}

#[test]
fn a_marked_clip_keeps_the_format_of_its_source() {
    let marker = Marker::default();
    let clip = marker.wrap(0, 0, buffer(2, vec![0.1, 0.2, 0.3, 0.4]));
    assert_eq!(clip.channels().get(), 2);
    assert_eq!(clip.sample_rate().get(), 22_050);
    assert_eq!(clip.collect::<Vec<_>>(), [0.1, 0.2, 0.3, 0.4]);
}

#[test]
fn an_empty_clip_never_marks() {
    let marker = Marker::default();
    let mut clip = marker.wrap(0, 5, buffer(1, Vec::new()));
    assert_eq!(clip.next(), None);
    assert_eq!(marker.current(), None);
}
