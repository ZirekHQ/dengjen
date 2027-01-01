//! Plays one message: its events, audio and index marks.

use std::io::{self, Write};

use crate::backend::{Audio, Backend, Chunks};
use crate::input::Input;
use crate::log_text::escaped;
use crate::protocol::Interrupt;
use crate::reply::{self, Replies};
use crate::settings::Settings;
use crate::utterance::{Mark, Utterance};

/// Why a message ends early.
enum Halt {
    Interrupted(Interrupt),
    Failed(String),
    Output(io::Error),
}

impl From<io::Error> for Halt {
    fn from(error: io::Error) -> Self {
        Self::Output(error)
    }
}

pub(crate) struct Player<'a, W> {
    input: &'a mut Input,
    replies: &'a mut Replies<W>,
    begun: bool,
}

impl<'a, W: Write> Player<'a, W> {
    pub(crate) fn new(input: &'a mut Input, replies: &'a mut Replies<W>) -> Self {
        Self {
            input,
            replies,
            begun: false,
        }
    }

    pub(crate) fn play(
        mut self,
        backend: &mut impl Backend,
        settings: &Settings,
        utterances: &[Utterance],
    ) -> io::Result<()> {
        let played = utterances
            .iter()
            .try_for_each(|utterance| self.utterance(backend, settings, utterance));
        match played {
            Ok(()) => self.replies.line(reply::END),
            Err(Halt::Interrupted(interrupt)) => self.replies.line(reply::interrupted(interrupt)),
            Err(Halt::Failed(error)) => self.fail(&error),
            Err(Halt::Output(error)) => Err(error),
        }
    }

    /// Reports the message as begun and stopped. Speech Dispatcher drops a refused message without
    /// telling the client, and a client that waits for the end would then wait forever.
    pub(crate) fn fail(mut self, error: &str) -> io::Result<()> {
        eprintln!("sd_dengjen: {}", escaped(error));
        self.begin()?;
        self.replies.line(reply::STOPPED)
    }

    fn begin(&mut self) -> io::Result<()> {
        if !self.begun {
            self.begun = true;
            self.replies.line(reply::SPEAKING)?;
            self.replies.line(reply::BEGIN)?;
        }
        Ok(())
    }

    fn utterance(
        &mut self,
        backend: &mut impl Backend,
        settings: &Settings,
        Utterance { text, marks }: &Utterance,
    ) -> Result<(), Halt> {
        if text.is_empty() {
            self.begin()?;
            return self.marks(marks);
        }
        let chunks = backend.synthesize(text, settings).map_err(Halt::Failed)?;
        self.begin()?;
        let length = text.chars().count();
        let (inside, after) = marks.split_at(marks.partition_point(|mark| mark.at < length));
        if inside.is_empty() {
            self.stream(chunks)?;
        } else {
            self.stream_around(inside, length, chunks)?;
        }
        self.marks(after)
    }

    fn check_interrupt(&mut self) -> Result<(), Halt> {
        self.input
            .interrupt()
            .map_or(Ok(()), |interrupt| Err(Halt::Interrupted(interrupt)))
    }

    fn marks(&mut self, marks: &[Mark]) -> Result<(), Halt> {
        marks.iter().try_for_each(|mark| {
            self.check_interrupt()?;
            Ok(self.replies.mark(&mark.name)?)
        })
    }

    fn stream(&mut self, chunks: Chunks<'_>) -> Result<(), Halt> {
        for chunk in chunks {
            self.check_interrupt()?;
            let Audio {
                sample_rate,
                samples,
            } = chunk.map_err(Halt::Failed)?;
            self.replies.audio(&samples, sample_rate)?;
        }
        Ok(())
    }

    /// Collects the whole utterance, then sends each mark after its share of the samples: a mark
    /// halfway through the text falls halfway through the audio.
    fn stream_around(
        &mut self,
        marks: &[Mark],
        length: usize,
        chunks: Chunks<'_>,
    ) -> Result<(), Halt> {
        let audio = self.collect(chunks)?;
        let mut sent = 0;
        for mark in marks {
            let until = share(audio.samples.len(), mark.at, length).max(sent);
            self.slice(&audio, sent, until)?;
            sent = until;
            self.check_interrupt()?;
            self.replies.mark(&mark.name)?;
        }
        self.slice(&audio, sent, audio.samples.len())?;
        self.check_interrupt()
    }

    /// Joins the chunks. When one fails, plays those before it.
    fn collect(&mut self, chunks: Chunks<'_>) -> Result<Audio, Halt> {
        let mut audio = Audio {
            sample_rate: 0,
            samples: Vec::new(),
        };
        for chunk in chunks {
            self.check_interrupt()?;
            match chunk {
                Ok(next) => append(&mut audio, next),
                Err(error) => {
                    self.slice(&audio, 0, audio.samples.len())?;
                    return Err(Halt::Failed(error));
                }
            }
        }
        Ok(audio)
    }

    fn slice(&mut self, audio: &Audio, from: usize, until: usize) -> io::Result<()> {
        match audio.samples.get(from..until) {
            Some(samples) if !samples.is_empty() => self.replies.audio(samples, audio.sample_rate),
            _ => Ok(()),
        }
    }
}

/// The joined audio takes the sample rate of its last chunk.
fn append(audio: &mut Audio, next: Audio) {
    audio.sample_rate = next.sample_rate;
    audio.samples.extend(next.samples);
}

/// `total * part / whole`, rounded down. `part` is below `whole`, so the result is below `total`.
fn share(total: usize, part: usize, whole: usize) -> usize {
    (total as u128 * part as u128 / whole as u128) as usize
}
