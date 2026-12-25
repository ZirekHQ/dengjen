//! Reads sentences aloud one after another, keeping one sentence queued ahead so there is no
//! gap between them, and reports which sentence is audible.

use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};

use crate::engine::{Clip, Engine, EngineError, Voice};

/// Names one reading, so events from a reading the window has replaced can be told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ReadingId(pub u64);

impl ReadingId {
    /// The id after this one.
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// Audio ready for the output: `channels` samples per frame, interleaved, in -1.0..1.0.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub sample_rate: NonZeroU32,
    pub channels: NonZeroU16,
    pub samples: Vec<f32>,
}

impl TryFrom<Clip> for Audio {
    type Error = String;

    /// Fails on a zero sample rate, a zero channel count, or samples that end inside a frame.
    fn try_from(clip: Clip) -> Result<Self, Self::Error> {
        let sample_rate =
            NonZeroU32::new(clip.sample_rate).ok_or("the voice has no sample rate")?;
        let channels = NonZeroU16::new(clip.channels).ok_or("the voice has no channels")?;
        if !clip
            .samples
            .len()
            .is_multiple_of(usize::from(channels.get()))
        {
            return Err("the clip ends inside a frame".to_owned());
        }
        let samples = clip
            .samples
            .into_iter()
            .map(|sample| f32::from(sample) / -f32::from(i16::MIN))
            .collect();
        Ok(Self {
            sample_rate,
            channels,
            samples,
        })
    }
}

/// A player queue: clips play in the order appended, each named by its sentence.
pub trait Output {
    fn append(&self, sentence: usize, audio: Audio);
    /// The sentence of the clip that has started playing, if any.
    fn playing(&self) -> Option<usize>;
    /// Clips appended and not yet finished, the playing one included.
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool;
    /// Drops every queued clip.
    fn clear(&self);
    fn pause(&self);
    fn play(&self);
}

/// Turns text into audio.
pub trait Synth {
    fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError>;
    fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError>;
}

impl Synth for Engine {
    fn speak(&mut self, voice: &Voice, text: &str) -> Result<Clip, EngineError> {
        Engine::speak(self, voice, text)
    }

    fn save(&mut self, voice: &Voice, text: &str, path: &Path) -> Result<(), EngineError> {
        Engine::save(self, voice, text, path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Read `sentences` from index `start` as reading `reading`, ending any reading in progress.
    Play {
        reading: ReadingId,
        sentences: Vec<String>,
        start: usize,
        voice: Voice,
    },
    /// Change the rate and pitch of the reading in progress, from its next sentence on.
    Tune {
        rate: Option<u8>,
        pitch: Option<u8>,
    },
    Pause,
    Resume,
    /// End the reading in progress.
    Stop,
    /// Write all of `text` to a WAV file. The reading in progress keeps its place; no sentence
    /// is queued until the save returns.
    Save {
        text: String,
        voice: Voice,
        path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The sentence at index `sentence` of `reading` started playing.
    Started {
        reading: ReadingId,
        sentence: usize,
    },
    /// `reading` ended: it played to its end, was stopped, or was replaced. Sent once per
    /// reading.
    Finished {
        reading: ReadingId,
    },
    /// The sentence at index `sentence` could not be synthesized; the reading goes on.
    Skipped {
        reading: ReadingId,
        sentence: usize,
        error: String,
    },
    /// `reading` cannot go on, for example because its voice did not load or the speech worker
    /// stopped. [`Event::Finished`] follows.
    Aborted {
        reading: ReadingId,
        error: String,
    },
    Saved(PathBuf),
    /// Saving failed; the reading in progress goes on.
    SaveFailed(String),
    /// Reading cannot run at all, for want of an audio output.
    Failed(String),
}

/// What became of a sentence that gave no clip.
enum Fault {
    /// Only this sentence cannot be read.
    Sentence(String),
    /// No sentence of the reading can be read.
    Reading(String),
}

impl From<EngineError> for Fault {
    fn from(error: EngineError) -> Self {
        match error {
            EngineError::Runtime(_)
            | EngineError::Load(_)
            | EngineError::UnsupportedChannels(_)
            | EngineError::SampleRate(_) => Self::Reading(format!("Reading stopped: {error}")),
            EngineError::WorkerStopped => {
                Self::Reading(format!("Reading stopped: {error}. Restart the app."))
            }
            EngineError::Speech(_) | EngineError::Other(_) | EngineError::Interrupted => {
                Self::Sentence(error.to_string())
            }
        }
    }
}

/// The audio for `text`, or `None` when its speech gave way to a command.
fn synthesize(synth: &mut impl Synth, voice: &Voice, text: &str) -> Option<Result<Audio, Fault>> {
    match synth.speak(voice, text) {
        Err(EngineError::Interrupted) => None,
        result => Some(
            result
                .map_err(Fault::from)
                .and_then(|clip| Audio::try_from(clip).map_err(Fault::Sentence)),
        ),
    }
}

struct Reading {
    id: ReadingId,
    sentences: Vec<String>,
    voice: Voice,
    next: usize,
    reported: Option<usize>,
}

/// The reading state machine: [`Reader::handle`] takes commands and [`Reader::tick`] advances
/// playback; both pass the events they cause to `emit`, in order.
pub struct Reader<S, O> {
    synth: S,
    output: O,
    reading: Option<Reading>,
}

impl<S: Synth, O: Output> Reader<S, O> {
    pub fn new(synth: S, output: O) -> Self {
        Self {
            synth,
            output,
            reading: None,
        }
    }

    pub fn output(&self) -> &O {
        &self.output
    }

    pub fn handle(&mut self, command: Command, mut emit: impl FnMut(Event)) {
        match command {
            Command::Play {
                reading,
                sentences,
                start,
                voice,
            } => self.play(reading, sentences, start, voice, &mut emit),
            Command::Tune { rate, pitch } => self.tune(rate, pitch),
            Command::Pause => self.output.pause(),
            Command::Resume => self.output.play(),
            Command::Stop => self.stop(&mut emit),
            Command::Save { text, voice, path } => emit(self.save(&text, &voice, path)),
        }
    }

    /// Reports a newly audible sentence, queues the next sentence when at most one clip is
    /// left, reports again, then reports the end of the reading. The audible sentence is
    /// reported before the next one is synthesized.
    pub fn tick(&mut self, mut emit: impl FnMut(Event)) {
        if self.reading.is_none() {
            return;
        }
        self.report_audible(&mut emit);
        self.queue_next(&mut emit);
        self.report_audible(&mut emit);
        if let Some(id) = self.finished() {
            self.reading = None;
            emit(Event::Finished { reading: id });
        }
    }

    fn play(
        &mut self,
        id: ReadingId,
        sentences: Vec<String>,
        start: usize,
        voice: Voice,
        emit: &mut impl FnMut(Event),
    ) {
        self.stop(emit);
        self.reading = Some(Reading {
            id,
            sentences,
            voice,
            next: start,
            reported: None,
        });
    }

    fn tune(&mut self, rate: Option<u8>, pitch: Option<u8>) {
        if let Some(reading) = self.reading.as_mut() {
            reading.voice.rate = rate;
            reading.voice.pitch = pitch;
        }
    }

    /// Empties the player and ends the reading in progress with [`Event::Finished`].
    fn stop(&mut self, emit: &mut impl FnMut(Event)) {
        self.output.clear();
        self.output.play();
        if let Some(reading) = self.reading.take() {
            emit(Event::Finished {
                reading: reading.id,
            });
        }
    }

    fn save(&mut self, text: &str, voice: &Voice, path: PathBuf) -> Event {
        match self.synth.save(voice, text, &path) {
            Ok(()) => Event::Saved(path),
            Err(error) => Event::SaveFailed(format!("Could not save {}: {error}", path.display())),
        }
    }

    /// Synthesizes the next sentence when at most one clip is left. A sentence that fails is
    /// reported as [`Event::Skipped`] and the reading moves past it, unless no
    /// sentence can be read, which ends the reading with [`Event::Aborted`]. A sentence
    /// whose speech gave way to a command stays next.
    fn queue_next(&mut self, emit: &mut impl FnMut(Event)) {
        if self.output.len() > 1 {
            return;
        }
        let Some(reading) = self.reading.as_mut() else {
            return;
        };
        let Some(text) = reading.sentences.get(reading.next) else {
            return;
        };
        let Some(result) = synthesize(&mut self.synth, &reading.voice, text) else {
            return;
        };
        let sentence = reading.next;
        reading.next += 1;
        let id = reading.id;
        self.queue(id, sentence, result, emit);
    }

    /// Queues the audio of `sentence`, or reports why there is none.
    fn queue(
        &mut self,
        reading: ReadingId,
        sentence: usize,
        result: Result<Audio, Fault>,
        emit: &mut impl FnMut(Event),
    ) {
        match result {
            Ok(audio) => self.output.append(sentence, audio),
            Err(Fault::Sentence(error)) => emit(Event::Skipped {
                reading,
                sentence,
                error,
            }),
            Err(Fault::Reading(error)) => {
                emit(Event::Aborted { reading, error });
                self.stop(emit);
            }
        }
    }

    /// Emits [`Event::Started`] when the playing clip names a sentence not yet reported.
    fn report_audible(&mut self, emit: &mut impl FnMut(Event)) {
        let Some(reading) = self.reading.as_mut() else {
            return;
        };
        let Some(sentence) = self.output.playing() else {
            return;
        };
        if reading.reported == Some(sentence) {
            return;
        }
        reading.reported = Some(sentence);
        emit(Event::Started {
            reading: reading.id,
            sentence,
        });
    }

    /// The id of the reading in progress once its player is empty and no sentence is left.
    fn finished(&self) -> Option<ReadingId> {
        self.reading
            .as_ref()
            .filter(|reading| self.output.is_empty() && reading.next >= reading.sentences.len())
            .map(|reading| reading.id)
    }
}
