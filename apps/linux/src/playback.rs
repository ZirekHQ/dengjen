//! The speech threads: a [`Reader`] driven by commands from the window, playing through the
//! default audio device while a [`Background`] worker makes its speech, and a save worker that
//! writes WAV files beside it.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SendError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use async_channel::Sender;
use rodio::buffer::SamplesBuffer;
use rodio::source::SeekError;
use rodio::{ChannelCount, DeviceSinkBuilder, MixerDeviceSink, Player, Sample, SampleRate, Source};

use crate::engine::{Clip, EngineError, Voice};
use crate::reader::{Audio, Command, Event, Output, Reader, Synth};

/// How often playback advances while no command arrives, and how often waiting speech looks
/// for a waiting command.
const TICK: Duration = Duration::from_millis(30);

/// Where the reading loop takes its commands from.
pub trait Inbox {
    fn recv_timeout(&self, timeout: Duration) -> Result<Command, RecvTimeoutError>;
}

impl Inbox for Receiver<Command> {
    fn recv_timeout(&self, timeout: Duration) -> Result<Command, RecvTimeoutError> {
        Receiver::recv_timeout(self, timeout)
    }
}

/// Whether commands were sent to the reading thread and not yet taken.
#[derive(Clone, Debug, Default)]
pub struct Pending(Arc<Waiting>);

#[derive(Debug, Default)]
struct Waiting {
    count: AtomicUsize,
    /// Wakes a [`Background`] that waits for speech, once per command sent.
    waker: Mutex<Option<mpsc::Sender<Message>>>,
}

impl Pending {
    pub fn any(&self) -> bool {
        self.0.count.load(Ordering::SeqCst) > 0
    }

    fn wake_with(&self, waker: mpsc::Sender<Message>) {
        *self.waker() = Some(waker);
    }

    /// Forgets the waker once its [`Background`] is gone.
    fn wake(&self) {
        let mut waker = self.waker();
        if waker
            .as_ref()
            .is_some_and(|sender| sender.send(Message::Command).is_err())
        {
            *waker = None;
        }
    }

    fn waker(&self) -> MutexGuard<'_, Option<mpsc::Sender<Message>>> {
        self.0.waker.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The window's end of the reading thread's command channel.
#[derive(Clone, Debug)]
pub struct CommandSender {
    sender: mpsc::Sender<Command>,
    pending: Pending,
}

impl CommandSender {
    /// Fails only when the reading thread is gone.
    pub fn send(&self, command: Command) -> Result<(), SendError<Command>> {
        self.pending.0.count.fetch_add(1, Ordering::SeqCst);
        self.sender.send(command).inspect_err(|_| {
            self.pending.0.count.fetch_sub(1, Ordering::SeqCst);
        })?;
        self.pending.wake();
        Ok(())
    }
}

/// The reading thread's end of the command channel.
#[derive(Debug)]
pub struct CommandReceiver {
    receiver: Receiver<Command>,
    pending: Pending,
}

impl CommandReceiver {
    /// Tells whether commands wait on this receiver.
    pub fn pending(&self) -> Pending {
        self.pending.clone()
    }
}

impl Inbox for CommandReceiver {
    fn recv_timeout(&self, timeout: Duration) -> Result<Command, RecvTimeoutError> {
        let command = self.receiver.recv_timeout(timeout)?;
        self.pending.0.count.fetch_sub(1, Ordering::SeqCst);
        Ok(command)
    }
}

/// A command channel whose receiver can tell that commands wait.
pub fn command_channel() -> (CommandSender, CommandReceiver) {
    let (sender, receiver) = mpsc::channel();
    let pending = Pending::default();
    let receiver = CommandReceiver {
        receiver,
        pending: pending.clone(),
    };
    (CommandSender { sender, pending }, receiver)
}

enum Job {
    Speak(Voice, String),
    Save(Voice, String, PathBuf),
}

enum Answer {
    Spoken(Result<Clip, EngineError>),
    Saved(Result<(), EngineError>),
}

/// What a waiting [`Background`] hears: the answer to a numbered job, or that a command was sent.
enum Message {
    Answer(u64, Answer),
    Command,
}

/// A [`Synth`] whose speech is made on its own worker thread. Waiting for a sentence gives way
/// to a waiting command with [`EngineError::Interrupted`] as soon as the command is sent, so
/// Stop, Pause and Play take effect while a sentence is still being made. The
/// sentence stays in hand: asking for the same text again picks up its clip. Each job has a
/// number, and only the latest job counts: the worker skips a job that a later one replaced
/// before it started, and an answer to a replaced job is dropped.
pub struct Background {
    jobs: mpsc::Sender<(u64, Job)>,
    messages: Receiver<Message>,
    latest: Arc<AtomicU64>,
    in_hand: Option<(Voice, String)>,
    pending: Pending,
    /// How often a wait checks that the worker still runs.
    poll: Duration,
    worker: JoinHandle<()>,
}

impl Background {
    /// Starts the worker thread, which ends once this value is dropped and its last job is done.
    pub fn spawn(synth: impl Synth + Send + 'static, pending: Pending) -> Self {
        Self::spawn_polling(synth, pending, TICK)
    }

    /// As [`Background::spawn`], with a wait that checks the worker every `poll`.
    pub fn spawn_polling(
        synth: impl Synth + Send + 'static,
        pending: Pending,
        poll: Duration,
    ) -> Self {
        let (jobs, job_receiver) = mpsc::channel();
        let (message_sender, messages) = mpsc::channel();
        pending.wake_with(message_sender.clone());
        let latest = Arc::new(AtomicU64::new(0));
        let current = Arc::clone(&latest);
        let worker =
            std::thread::spawn(move || serve(synth, &job_receiver, &current, &message_sender));
        Self {
            jobs,
            messages,
            latest,
            in_hand: None,
            pending,
            poll,
            worker,
        }
    }

    /// Replaces any earlier job, so the worker skips it if it has not started.
    fn ask(&mut self, job: Job) -> Result<(), EngineError> {
        self.in_hand = None;
        let number = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        self.jobs
            .send((number, job))
            .map_err(|_| EngineError::WorkerStopped)
    }

    /// The answer to the latest job, or `None` when a command was sent, a replaced job was
    /// answered, or `poll` passed.
    fn answer(&self) -> Result<Option<Answer>, EngineError> {
        match self.messages.recv_timeout(self.poll) {
            Ok(Message::Answer(number, answer)) if number == self.latest.load(Ordering::SeqCst) => {
                Ok(Some(answer))
            }
            Ok(_) => Ok(None),
            Err(_) if self.worker.is_finished() => Err(EngineError::WorkerStopped),
            Err(_) => Ok(None),
        }
    }

    fn wait_spoken(&mut self) -> Result<Clip, EngineError> {
        loop {
            if self.pending.any() {
                return Err(EngineError::Interrupted);
            }
            if let Some(Answer::Spoken(result)) = self.answer()? {
                self.in_hand = None;
                return result;
            }
        }
    }

    fn wait_saved(&mut self) -> Result<(), EngineError> {
        loop {
            if let Some(Answer::Saved(result)) = self.answer()? {
                return result;
            }
        }
    }
}

impl Synth for Background {
    fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        let job = (voice.clone(), text.to_owned());
        if self.in_hand.as_ref() != Some(&job) {
            self.ask(Job::Speak(job.0.clone(), job.1.clone()))?;
            self.in_hand = Some(job);
        }
        self.wait_spoken()
    }

    /// Waits for the save to end, whatever commands arrive.
    fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        self.ask(Job::Save(voice.clone(), text.to_owned(), path.to_owned()))?;
        self.wait_saved()
    }
}

/// Does each job in turn, skipping any that `latest` no longer names, until the jobs or the
/// messages channel closes.
fn serve(
    mut synth: impl Synth,
    jobs: &Receiver<(u64, Job)>,
    latest: &AtomicU64,
    messages: &mpsc::Sender<Message>,
) {
    let answered = jobs
        .iter()
        .filter(|(number, _)| *number == latest.load(Ordering::SeqCst))
        .map(|(number, job)| Message::Answer(number, perform(&mut synth, job)));
    for message in answered {
        if messages.send(message).is_err() {
            return;
        }
    }
}

fn perform(synth: &mut impl Synth, job: Job) -> Answer {
    match job {
        Job::Speak(voice, text) => Answer::Spoken(synth.speak(&voice, &text)),
        Job::Save(voice, text, path) => Answer::Saved(synth.save(&voice, &text, &path)),
    }
}

/// The clip that began playing last, as `(generation, sentence)`, shared with the audio thread.
#[derive(Clone, Debug, Default)]
pub struct Marker(Arc<Mutex<Option<(u64, usize)>>>);

impl Marker {
    /// `source` as the clip of `sentence`, queued in `generation`: it marks itself when its
    /// first sample is taken.
    pub fn wrap<S: Source>(&self, generation: u64, sentence: usize, source: S) -> Marked<S> {
        Marked {
            source,
            marker: self.clone(),
            tag: (generation, sentence),
            started: false,
        }
    }

    /// The `(generation, sentence)` of the clip that began playing last.
    pub fn current(&self) -> Option<(u64, usize)> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, tag: (u64, usize)) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(tag);
    }
}

/// A clip that marks its sentence on a [`Marker`] when it starts playing.
pub struct Marked<S> {
    source: S,
    marker: Marker,
    tag: (u64, usize),
    started: bool,
}

impl<S: Source> Iterator for Marked<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.source.next()?;
        if !self.started {
            self.started = true;
            self.marker.set(self.tag);
        }
        Some(sample)
    }
}

impl<S: Source> Source for Marked<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)
    }
}

/// The default audio device. Dropping it stops playback.
pub struct RodioOutput {
    player: Player,
    marker: Marker,
    /// Counts [`Output::clear`] calls, so a mark left by a cleared clip is not reported.
    generation: Cell<u64>,
    _device: MixerDeviceSink,
}

impl RodioOutput {
    /// Opens the default audio device.
    pub fn open() -> Result<Self, String> {
        let mut device = DeviceSinkBuilder::open_default_sink()
            .map_err(|error| format!("no audio output: {error}"))?;
        device.log_on_drop(false);
        let player = Player::connect_new(device.mixer());
        Ok(Self {
            player,
            marker: Marker::default(),
            generation: Cell::new(0),
            _device: device,
        })
    }
}

impl Output for RodioOutput {
    fn append(&self, sentence: usize, audio: Audio) {
        let clip = SamplesBuffer::new(audio.channels, audio.sample_rate, audio.samples);
        self.player
            .append(self.marker.wrap(self.generation.get(), sentence, clip));
    }

    fn playing(&self) -> Option<usize> {
        let generation = self.generation.get();
        self.marker
            .current()
            .filter(|(marked, _)| !self.player.empty() && *marked == generation)
            .map(|(_, sentence)| sentence)
    }

    fn len(&self) -> usize {
        self.player.len()
    }

    fn is_empty(&self) -> bool {
        self.player.empty()
    }

    fn clear(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.player.clear();
    }

    fn pause(&self) {
        self.player.pause();
    }

    fn play(&self) {
        self.player.play();
    }
}

/// An output with no audio device: it holds nothing and plays nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Silent;

impl Output for Silent {
    fn append(&self, _sentence: usize, _audio: Audio) {}

    fn playing(&self) -> Option<usize> {
        None
    }

    fn len(&self) -> usize {
        0
    }

    fn is_empty(&self) -> bool {
        true
    }

    fn clear(&self) {}

    fn pause(&self) {}

    fn play(&self) {}
}

/// Opens the audio device, then reads until the command channel closes or the event receiver
/// is gone, with speech made by `synth` on a [`Background`] worker. Without an audio device
/// it reports [`Event::Failed`] and returns.
pub fn run(synth: impl Synth + Send + 'static, commands: &CommandReceiver, events: &Sender<Event>) {
    match RodioOutput::open() {
        Ok(output) => {
            let synth = Background::spawn(synth, commands.pending());
            read(&mut Reader::new(synth, output), commands, events);
        }
        Err(error) => {
            // The window is gone when this send fails, so there is no one left to tell.
            let _ = events.send_blocking(Event::Failed(error));
        }
    }
}

/// Serves [`Command::Save`] with no audio device, so saving neither waits for reading nor
/// needs a sound card. Returns when the command channel closes or the event
/// receiver is gone.
pub fn run_saves(synth: impl Synth, commands: &Receiver<Command>, events: &Sender<Event>) {
    read(&mut Reader::new(Guarded(synth), Silent), commands, events);
}

/// A [`Synth`] whose panicking save fails that save only, so later saves are still served.
struct Guarded<S>(S);

impl<S: Synth> Synth for Guarded<S> {
    fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        self.0.speak(voice, text)
    }

    fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        catch_unwind(AssertUnwindSafe(|| self.0.save(voice, text, path)))
            .unwrap_or_else(|_| Err(EngineError::Other("saving stopped unexpectedly".to_owned())))
    }
}

/// Feeds `reader` each command and a tick at least every `TICK`, until the command channel
/// closes or the event receiver is gone. Each event is sent as the reader emits it, so the
/// window hears of a sentence before the next one is synthesized.
pub fn read<S: Synth, O: Output>(
    reader: &mut Reader<S, O>,
    commands: &impl Inbox,
    events: &Sender<Event>,
) {
    loop {
        let mut alive = true;
        let mut emit = |event| alive &= events.send_blocking(event).is_ok();
        match commands.recv_timeout(TICK) {
            Ok(command) => reader.handle(command, &mut emit),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        reader.tick(&mut emit);
        if !alive {
            return;
        }
    }
}
