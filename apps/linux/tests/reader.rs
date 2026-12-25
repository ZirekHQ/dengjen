// The reading state machine.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dengjen_gtk::engine::{Clip, EngineError, Voice};
use dengjen_gtk::reader::{Audio, Command, Event, Output, Reader, ReadingId, Synth};
use dengjen_tts::DengjenError;

const FIRST: ReadingId = ReadingId(1);
const SECOND: ReadingId = ReadingId(2);

fn engine_error(message: &str) -> EngineError {
    EngineError::Other(message.to_owned())
}

fn voice() -> Voice {
    Voice {
        key: "ku_TR-berfin_renas-medium".to_owned(),
        rate: Some(14),
        pitch: None,
    }
}

fn clip() -> Clip {
    Clip {
        sample_rate: 22_050,
        channels: 1,
        samples: vec![0, 16_384],
    }
}

fn started(reading: ReadingId, sentence: usize) -> Event {
    Event::Started { reading, sentence }
}

fn finished(reading: ReadingId) -> Event {
    Event::Finished { reading }
}

fn skipped(reading: ReadingId, sentence: usize, error: &str) -> Event {
    Event::Skipped {
        reading,
        sentence,
        error: error.to_owned(),
    }
}

/// A player queue: the front clip is the one playing.
#[derive(Default)]
struct OutputState {
    queue: RefCell<VecDeque<(usize, Audio)>>,
    appended: RefCell<Vec<(usize, Audio)>>,
    calls: RefCell<Vec<&'static str>>,
}

#[derive(Clone, Default)]
struct FakeOutput(Rc<OutputState>);

impl Output for FakeOutput {
    fn append(&self, sentence: usize, audio: Audio) {
        self.0.appended.borrow_mut().push((sentence, audio.clone()));
        self.0.queue.borrow_mut().push_back((sentence, audio));
    }
    fn playing(&self) -> Option<usize> {
        self.0.queue.borrow().front().map(|(sentence, _)| *sentence)
    }
    fn len(&self) -> usize {
        self.0.queue.borrow().len()
    }
    fn is_empty(&self) -> bool {
        self.0.queue.borrow().is_empty()
    }
    fn clear(&self) {
        self.0.queue.borrow_mut().clear();
        self.0.calls.borrow_mut().push("clear");
    }
    fn pause(&self) {
        self.0.calls.borrow_mut().push("pause");
    }
    fn play(&self) {
        self.0.calls.borrow_mut().push("play");
    }
}

#[derive(Default)]
struct SynthState {
    results: RefCell<VecDeque<Result<Clip, EngineError>>>,
    speak_calls: RefCell<Vec<(Voice, String)>>,
    /// How many events had been emitted when each speak call began.
    events_before_speak: RefCell<Vec<usize>>,
    save_error: RefCell<Option<&'static str>>,
    save_calls: RefCell<Vec<(Voice, String, PathBuf)>>,
}

type Log = Rc<RefCell<Vec<Event>>>;

#[derive(Clone)]
struct FakeSynth {
    state: Rc<SynthState>,
    log: Log,
}

impl Synth for FakeSynth {
    fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        self.state
            .events_before_speak
            .borrow_mut()
            .push(self.log.borrow().len());
        self.state
            .speak_calls
            .borrow_mut()
            .push((voice.clone(), text.to_owned()));
        self.state
            .results
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Ok(clip()))
    }
    fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        self.state.save_calls.borrow_mut().push((
            voice.clone(),
            text.to_owned(),
            path.to_path_buf(),
        ));
        match *self.state.save_error.borrow() {
            Some(message) => Err(engine_error(message)),
            None => Ok(()),
        }
    }
}

struct Rig {
    reader: Reader<FakeSynth, FakeOutput>,
    synth: Rc<SynthState>,
    output: Rc<OutputState>,
    log: Log,
}

impl Rig {
    fn new() -> Self {
        let log = Log::default();
        let synth = FakeSynth {
            state: Rc::default(),
            log: log.clone(),
        };
        let output = FakeOutput::default();
        Self {
            synth: synth.state.clone(),
            output: output.0.clone(),
            reader: Reader::new(synth, output),
            log,
        }
    }

    /// The events one tick emits.
    fn tick(&mut self) -> Vec<Event> {
        let from = self.log.borrow().len();
        let log = self.log.clone();
        self.reader.tick(|event| log.borrow_mut().push(event));
        self.log.borrow()[from..].to_vec()
    }

    /// The events one command emits.
    fn handle(&mut self, command: Command) -> Vec<Event> {
        let from = self.log.borrow().len();
        let log = self.log.clone();
        self.reader
            .handle(command, |event| log.borrow_mut().push(event));
        self.log.borrow()[from..].to_vec()
    }

    /// The playing clip ends and the next one in the queue starts.
    fn finish_clip(&self) {
        self.output.queue.borrow_mut().pop_front();
    }

    fn queued(&self) -> Vec<usize> {
        self.output
            .queue
            .borrow()
            .iter()
            .map(|(sentence, _)| *sentence)
            .collect()
    }

    fn spoken(&self) -> Vec<String> {
        self.synth
            .speak_calls
            .borrow()
            .iter()
            .map(|(_, text)| text.clone())
            .collect()
    }

    fn fail_next(&self, results: impl IntoIterator<Item = Result<Clip, EngineError>>) {
        self.synth.results.borrow_mut().extend(results);
    }
}

fn play(reading: ReadingId, sentences: &[&str], start: usize) -> Command {
    Command::Play {
        reading,
        sentences: sentences.iter().map(|s| (*s).to_owned()).collect(),
        start,
        voice: voice(),
    }
}

fn save(text: &str, path: &str) -> Command {
    Command::Save {
        text: text.to_owned(),
        voice: voice(),
        path: PathBuf::from(path),
    }
}

// Samples divide by 32768 and keep their channel count
#[test]
fn clip_converts_to_audio_at_full_scale() {
    let audio = Audio::try_from(Clip {
        sample_rate: 22_050,
        channels: 1,
        samples: vec![i16::MIN, 0, 16_384, i16::MAX],
    })
    .unwrap();
    assert_eq!(audio.sample_rate, NonZeroU32::new(22_050).unwrap());
    assert_eq!(audio.channels, NonZeroU16::MIN);
    assert_eq!(audio.samples, [-1.0, 0.0, 0.5, 32_767.0 / 32_768.0]);
}

#[test]
fn a_stereo_clip_converts_with_two_channels() {
    let audio = Audio::try_from(Clip {
        sample_rate: 44_100,
        channels: 2,
        samples: vec![16_384, -16_384, 0, i16::MIN],
    })
    .unwrap();
    assert_eq!(audio.channels.get(), 2);
    assert_eq!(audio.sample_rate.get(), 44_100);
    assert_eq!(audio.samples, [0.5, -0.5, 0.0, -1.0]);
}

#[test]
fn clip_without_samples_converts_to_empty_audio() {
    let audio = Audio::try_from(Clip {
        sample_rate: 16_000,
        channels: 1,
        samples: vec![],
    })
    .unwrap();
    assert_eq!(audio.sample_rate.get(), 16_000);
    assert!(audio.samples.is_empty());
}

#[test]
fn clip_with_zero_sample_rate_is_an_error() {
    let result = Audio::try_from(Clip {
        sample_rate: 0,
        channels: 1,
        samples: vec![0],
    });
    assert_eq!(result, Err("the voice has no sample rate".to_owned()));
}

#[test]
fn clip_with_zero_channels_is_an_error() {
    let result = Audio::try_from(Clip {
        sample_rate: 22_050,
        channels: 0,
        samples: vec![0],
    });
    assert_eq!(result, Err("the voice has no channels".to_owned()));
}

// Audio is whole interleaved frames
#[test]
fn clip_that_ends_inside_a_frame_is_an_error() {
    let result = Audio::try_from(Clip {
        sample_rate: 22_050,
        channels: 2,
        samples: vec![1, 2, 3],
    });
    assert_eq!(result, Err("the clip ends inside a frame".to_owned()));
}

#[test]
fn play_resets_output_and_synthesizes_nothing_until_a_tick() {
    let mut rig = Rig::new();
    assert_eq!(rig.handle(play(FIRST, &["A", "B"], 0)), []);
    assert_eq!(*rig.output.calls.borrow(), ["clear", "play"]);
    assert!(rig.synth.speak_calls.borrow().is_empty());
}

#[test]
fn idle_tick_emits_nothing_and_touches_nothing() {
    let mut rig = Rig::new();
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.tick(), []);
    assert!(rig.synth.speak_calls.borrow().is_empty());
    assert!(rig.output.calls.borrow().is_empty());
}

// One sentence ahead, each Started once, one Finished
#[test]
fn reads_three_sentences_one_ahead_and_finishes_once() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));

    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(rig.spoken(), ["A"]);
    assert_eq!(rig.queued(), [0]);

    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A", "B"]);
    assert_eq!(rig.queued(), [0, 1]);

    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A", "B"]);

    rig.finish_clip();
    assert_eq!(rig.tick(), [started(FIRST, 1)]);
    assert_eq!(rig.spoken(), ["A", "B", "C"]);
    assert_eq!(rig.queued(), [1, 2]);

    rig.finish_clip();
    assert_eq!(rig.tick(), [started(FIRST, 2)]);
    assert_eq!(rig.tick(), []);

    rig.finish_clip();
    assert_eq!(rig.tick(), [finished(FIRST)]);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A", "B", "C"]);
}

// Speech that gave way to a waiting command skips
// nothing and the same sentence is asked for again
#[test]
fn an_interrupted_sentence_emits_nothing_and_is_asked_for_again() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B"], 0));
    rig.fail_next([Err(EngineError::Interrupted)]);

    assert_eq!(rig.tick(), []);
    assert!(rig.queued().is_empty());

    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(rig.spoken(), ["A", "A"]);
    assert_eq!(rig.queued(), [0]);
}

#[test]
fn started_is_reported_before_the_next_sentence_is_synthesized() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    rig.tick();
    rig.tick();
    rig.finish_clip();
    let before = rig.log.borrow().len();
    assert_eq!(rig.tick(), [started(FIRST, 1)]);
    assert_eq!(rig.spoken(), ["A", "B", "C"]);
    assert_eq!(
        rig.synth.events_before_speak.borrow().last(),
        Some(&(before + 1)),
        "Started(1) was emitted before C was synthesized"
    );
}

#[test]
fn started_is_not_repeated_while_the_same_sentence_plays() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    for _ in 0..3 {
        assert_eq!(rig.tick(), []);
    }
}

// The next sentence is queued only when at most one clip is left
#[test]
fn nothing_is_queued_while_two_clips_are_waiting() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    for _ in 0..4 {
        rig.tick();
    }
    assert_eq!(rig.spoken(), ["A", "B"]);
    assert_eq!(rig.output.appended.borrow().len(), 2);
}

#[test]
fn each_queued_clip_names_its_sentence() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 1));
    rig.tick();
    rig.tick();
    let appended = rig.output.appended.borrow();
    let sentences: Vec<usize> = appended.iter().map(|(sentence, _)| *sentence).collect();
    assert_eq!(sentences, [1, 2]);
    assert_eq!(
        appended[0].1,
        Audio {
            sample_rate: NonZeroU32::new(22_050).unwrap(),
            channels: NonZeroU16::MIN,
            samples: vec![0.0, 0.5],
        }
    );
}

// The audible sentence is the clip that plays, not a count of queued clips
#[test]
fn the_audible_sentence_comes_from_the_playing_clip() {
    let mut rig = Rig::new();
    rig.fail_next([Ok(clip()), Err(engine_error("bad")), Ok(clip())]);
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(rig.tick(), [skipped(FIRST, 1, "bad")]);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.queued(), [0, 2]);
    rig.finish_clip();
    assert_eq!(rig.tick(), [started(FIRST, 2)]);
}

#[test]
fn a_stereo_voice_is_read() {
    let mut rig = Rig::new();
    rig.fail_next([Ok(Clip {
        sample_rate: 44_100,
        channels: 2,
        samples: vec![0, 0, 16_384, 16_384],
    })]);
    rig.handle(play(FIRST, &["A"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(rig.output.appended.borrow()[0].1.channels.get(), 2);
}

#[test]
fn the_play_voice_is_passed_to_the_synth() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A"], 0));
    rig.tick();
    assert_eq!(*rig.synth.speak_calls.borrow(), [(voice(), "A".to_owned())]);
}

// Slider changes apply live, from the next sentence synthesized
#[test]
fn tune_applies_to_the_next_sentence_of_the_reading() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    rig.tick();
    assert_eq!(
        rig.handle(Command::Tune {
            rate: Some(20),
            pitch: Some(60),
        }),
        []
    );
    rig.tick();
    let calls = rig.synth.speak_calls.borrow();
    assert_eq!(calls[0].0, voice());
    assert_eq!(
        calls[1].0,
        Voice {
            rate: Some(20),
            pitch: Some(60),
            ..voice()
        }
    );
    assert_eq!(calls[1].1, "B");
}

// Tune back to the middle of the slider sends no override
#[test]
fn tune_to_neutral_clears_the_override() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B"], 0));
    rig.tick();
    rig.handle(Command::Tune {
        rate: None,
        pitch: None,
    });
    rig.tick();
    let calls = rig.synth.speak_calls.borrow();
    assert_eq!(calls[1].0.rate, None);
    assert_eq!(calls[1].0.pitch, None);
}

// Tune with no reading changes nothing; the next Play uses its own voice
#[test]
fn tune_without_a_reading_is_ignored() {
    let mut rig = Rig::new();
    assert_eq!(
        rig.handle(Command::Tune {
            rate: Some(30),
            pitch: None,
        }),
        []
    );
    assert!(rig.output.calls.borrow().is_empty());
    rig.handle(play(FIRST, &["A"], 0));
    rig.tick();
    assert_eq!(rig.synth.speak_calls.borrow()[0].0, voice());
}

#[test]
fn play_starts_at_the_given_sentence() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 2));
    assert_eq!(rig.tick(), [started(FIRST, 2)]);
    assert_eq!(rig.spoken(), ["C"]);
    rig.finish_clip();
    assert_eq!(rig.tick(), [finished(FIRST)]);
}

#[test]
fn play_past_the_last_sentence_finishes_at_once_without_speaking() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B"], 2));
    assert_eq!(rig.tick(), [finished(FIRST)]);
    assert_eq!(rig.tick(), []);
    assert!(rig.synth.speak_calls.borrow().is_empty());
}

#[test]
fn play_with_no_sentences_finishes_at_once() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &[], 0));
    assert_eq!(rig.tick(), [finished(FIRST)]);
    assert_eq!(rig.tick(), []);
}

#[test]
fn a_speak_error_skips_the_sentence_and_reads_on() {
    let mut rig = Rig::new();
    rig.fail_next([Err(engine_error("boom"))]);
    rig.handle(play(FIRST, &["A", "B"], 0));
    assert_eq!(rig.tick(), [skipped(FIRST, 0, "boom")]);
    assert_eq!(*rig.output.calls.borrow(), ["clear", "play"]);
    assert_eq!(rig.tick(), [started(FIRST, 1)]);
    assert_eq!(rig.spoken(), ["A", "B"]);
    rig.finish_clip();
    assert_eq!(rig.tick(), [finished(FIRST)]);
}

#[test]
fn a_speak_error_on_a_later_sentence_keeps_the_playing_clip() {
    let mut rig = Rig::new();
    rig.fail_next([Ok(clip()), Err(engine_error("second failed"))]);
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(rig.tick(), [skipped(FIRST, 1, "second failed")]);
    assert_eq!(rig.queued(), [0]);
    assert_eq!(*rig.output.calls.borrow(), ["clear", "play"]);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.queued(), [0, 2]);
    assert_eq!(rig.spoken(), ["A", "B", "C"]);
}

#[test]
fn a_zero_sample_rate_clip_is_skipped() {
    let mut rig = Rig::new();
    rig.fail_next([Ok(Clip {
        sample_rate: 0,
        channels: 1,
        samples: vec![1, 2],
    })]);
    rig.handle(play(FIRST, &["A", "B"], 0));
    assert_eq!(
        rig.tick(),
        [skipped(FIRST, 0, "the voice has no sample rate")]
    );
    assert!(rig.output.appended.borrow().is_empty());
    assert_eq!(rig.tick(), [started(FIRST, 1)]);
}

#[test]
fn a_reading_where_every_sentence_fails_ends_with_finished() {
    let mut rig = Rig::new();
    rig.fail_next([Err(engine_error("x")), Err(engine_error("y"))]);
    rig.handle(play(FIRST, &["A", "B"], 0));
    assert_eq!(rig.tick(), [skipped(FIRST, 0, "x")]);
    assert_eq!(rig.tick(), [skipped(FIRST, 1, "y"), finished(FIRST)]);
    assert_eq!(rig.tick(), []);
}

fn aborted(reading: ReadingId, error: &str) -> Event {
    Event::Aborted {
        reading,
        error: error.to_owned(),
    }
}

#[test]
fn a_voice_that_cannot_load_ends_the_reading_at_once() {
    let mut rig = Rig::new();
    let cause = DengjenError::FailedToLoadResource("no model".to_owned());
    let message = format!("Reading stopped: {cause}");
    rig.fail_next([Err(EngineError::Load(cause))]);
    rig.handle(play(FIRST, &["A", "B"], 0));
    assert_eq!(rig.tick(), [aborted(FIRST, &message), finished(FIRST)]);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A"]);
}

#[test]
fn a_voice_with_unsupported_audio_ends_the_reading_at_once() {
    let mut rig = Rig::new();
    rig.fail_next([Err(EngineError::UnsupportedChannels(3))]);
    rig.handle(play(FIRST, &["A", "B"], 0));
    assert_eq!(
        rig.tick(),
        [
            aborted(FIRST, "Reading stopped: unsupported channel count 3"),
            finished(FIRST)
        ]
    );
    assert_eq!(rig.spoken(), ["A"]);
}

#[test]
fn a_stopped_speech_worker_ends_the_reading() {
    let mut rig = Rig::new();
    rig.fail_next([Ok(clip()), Err(EngineError::WorkerStopped)]);
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(
        rig.tick(),
        [
            aborted(
                FIRST,
                "Reading stopped: the speech worker stopped. Restart the app."
            ),
            finished(FIRST)
        ]
    );
    assert!(rig.queued().is_empty());
    assert_eq!(rig.tick(), []);
}

#[test]
fn pause_and_resume_call_the_output_and_emit_nothing() {
    let mut rig = Rig::new();
    assert_eq!(rig.handle(Command::Pause), []);
    assert_eq!(rig.handle(Command::Resume), []);
    assert_eq!(*rig.output.calls.borrow(), ["pause", "play"]);
}

#[test]
fn pause_does_not_stop_the_reading_state() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B"], 0));
    rig.tick();
    rig.handle(Command::Pause);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A", "B"]);
}

#[test]
fn stop_clears_output_sends_finished_and_goes_idle() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    rig.tick();
    rig.output.calls.borrow_mut().clear();
    assert_eq!(rig.handle(Command::Stop), [finished(FIRST)]);
    assert_eq!(*rig.output.calls.borrow(), ["clear", "play"]);
    assert!(rig.queued().is_empty());
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A"]);
}

#[test]
fn stop_while_idle_resets_the_output_and_sends_nothing() {
    let mut rig = Rig::new();
    assert_eq!(rig.handle(Command::Stop), []);
    assert_eq!(*rig.output.calls.borrow(), ["clear", "play"]);
    assert_eq!(rig.tick(), []);
}

#[test]
fn stop_after_the_reading_finished_sends_nothing() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A"], 0));
    rig.tick();
    rig.finish_clip();
    assert_eq!(rig.tick(), [finished(FIRST)]);
    assert_eq!(rig.handle(Command::Stop), []);
}

#[test]
fn play_while_reading_finishes_the_old_reading_and_restarts() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    assert_eq!(rig.handle(play(SECOND, &["X", "Y"], 1)), [finished(FIRST)]);
    assert!(rig.queued().is_empty());
    assert_eq!(rig.tick(), [started(SECOND, 1)]);
    assert_eq!(rig.spoken(), ["A", "Y"]);
    rig.finish_clip();
    assert_eq!(rig.tick(), [finished(SECOND)]);
}

#[test]
fn a_new_reading_reports_started_at_the_same_index_again() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    rig.handle(play(SECOND, &["P", "Q"], 0));
    assert_eq!(rig.tick(), [started(SECOND, 0)]);
    assert_eq!(rig.spoken(), ["A", "P"]);
}

#[test]
fn save_success_reports_saved_with_the_path() {
    let mut rig = Rig::new();
    let path = PathBuf::from("out").join("read.wav");
    let events = rig.handle(Command::Save {
        text: "Silav.".to_owned(),
        voice: voice(),
        path: path.clone(),
    });
    assert_eq!(events, [Event::Saved(path.clone())]);
    assert_eq!(
        *rig.synth.save_calls.borrow(),
        [(voice(), "Silav.".to_owned(), path)]
    );
    assert!(rig.output.calls.borrow().is_empty());
}

#[test]
fn save_failure_reports_save_failed_with_the_message() {
    let mut rig = Rig::new();
    *rig.synth.save_error.borrow_mut() = Some("disk full");
    assert_eq!(
        rig.handle(save("Silav.", "out.wav")),
        [Event::SaveFailed(
            "Could not save out.wav: disk full".to_owned()
        )]
    );
}

#[test]
fn a_failed_save_leaves_the_reading_in_progress_untouched() {
    let mut rig = Rig::new();
    *rig.synth.save_error.borrow_mut() = Some("disk full");
    rig.handle(play(FIRST, &["A", "B", "C"], 0));
    assert_eq!(rig.tick(), [started(FIRST, 0)]);
    let calls_before = rig.output.calls.borrow().clone();
    assert_eq!(
        rig.handle(save("A B C", "out.wav")),
        [Event::SaveFailed(
            "Could not save out.wav: disk full".to_owned()
        )]
    );
    assert_eq!(*rig.output.calls.borrow(), calls_before);
    assert_eq!(rig.queued(), [0]);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A", "B"]);
    rig.finish_clip();
    assert_eq!(rig.tick(), [started(FIRST, 1)]);
}

#[test]
fn a_successful_save_leaves_the_reading_in_progress_untouched() {
    let mut rig = Rig::new();
    rig.handle(play(FIRST, &["A", "B"], 0));
    rig.tick();
    assert_eq!(
        rig.handle(save("A B", "ok.wav")),
        [Event::Saved(PathBuf::from("ok.wav"))]
    );
    assert_eq!(rig.queued(), [0]);
    assert_eq!(rig.tick(), []);
    assert_eq!(rig.spoken(), ["A", "B"]);
}
