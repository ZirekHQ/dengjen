//! The speech thread: synthesizes sentence by sentence, keeps one sentence queued ahead so
//! there is no gap between them, and reports which sentence is audible.

use std::collections::VecDeque;
use std::num::NonZero;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use async_channel::Sender;
use rodio::buffer::SamplesBuffer;
use rodio::{ChannelCount, DeviceSinkBuilder, Player};

use crate::engine::{Clip, Engine, Voice};

pub enum Command {
    /// Read `sentences` from index `start`.
    Play {
        sentences: Vec<String>,
        start: usize,
        voice: Voice,
    },
    Pause,
    Resume,
    Stop,
    /// Write all of `text` to a WAV file.
    Save {
        text: String,
        voice: Voice,
        path: PathBuf,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// The sentence at this index started playing.
    Started(usize),
    Finished,
    Saved(PathBuf),
    Failed(String),
}

const TICK: Duration = Duration::from_millis(30);

/// The sentence being heard: `queued` lists the sentences handed to the player in order, and
/// `remaining` is how many of them have not finished.
pub fn audible(queued: &VecDeque<usize>, remaining: usize) -> Option<usize> {
    queued
        .len()
        .checked_sub(remaining)
        .filter(|_| remaining > 0)
        .and_then(|index| queued.get(index).copied())
}

#[derive(Default)]
struct Reading {
    sentences: Vec<String>,
    voice: Option<Voice>,
    next: usize,
    queued: VecDeque<usize>,
    reported: Option<usize>,
}

impl Reading {
    fn active(&self) -> bool {
        self.voice.is_some()
    }
}

/// Runs until the command channel closes. Events go to `events`; a send error means the
/// window is gone, so the thread stops.
pub fn run(engine: &mut Engine, commands: &Receiver<Command>, events: &Sender<Event>) {
    let mut output = match DeviceSinkBuilder::open_default_sink() {
        Ok(output) => output,
        Err(error) => {
            let _ = events.send_blocking(Event::Failed(format!("no audio output: {error}")));
            return;
        }
    };
    output.log_on_drop(false);
    let sink = Player::connect_new(output.mixer());
    let mut reading = Reading::default();
    loop {
        match commands.recv_timeout(TICK) {
            Ok(command) => {
                if !handle_command(command, engine, &sink, &mut reading, events) {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if !tick(engine, &sink, &mut reading, events) {
            return;
        }
    }
}

/// The clip as the player's mono source. Fails on a zero sample rate.
fn buffer(clip: Clip) -> Result<SamplesBuffer, String> {
    let sample_rate = NonZero::new(clip.sample_rate).ok_or("the voice has no sample rate")?;
    let samples: Vec<f32> = clip
        .samples
        .into_iter()
        .map(|sample| f32::from(sample) / -f32::from(i16::MIN))
        .collect();
    Ok(SamplesBuffer::new(ChannelCount::MIN, sample_rate, samples))
}

fn reset(sink: &Player, reading: &mut Reading) {
    sink.clear();
    sink.play();
    *reading = Reading::default();
}

fn handle_command(
    command: Command,
    engine: &mut Engine,
    sink: &Player,
    reading: &mut Reading,
    events: &Sender<Event>,
) -> bool {
    match command {
        Command::Play {
            sentences,
            start,
            voice,
        } => {
            reset(sink, reading);
            reading.sentences = sentences;
            reading.next = start;
            reading.voice = Some(voice);
            true
        }
        Command::Pause => {
            sink.pause();
            true
        }
        Command::Resume => {
            sink.play();
            true
        }
        Command::Stop => {
            reset(sink, reading);
            true
        }
        Command::Save { text, voice, path } => {
            let event = match engine.save(&voice, &text, &path) {
                Ok(()) => Event::Saved(path),
                Err(error) => Event::Failed(error),
            };
            events.send_blocking(event).is_ok()
        }
    }
}

fn tick(engine: &mut Engine, sink: &Player, reading: &mut Reading, events: &Sender<Event>) -> bool {
    if !reading.active() {
        return true;
    }
    if sink.len() <= 1 && reading.next < reading.sentences.len() {
        let index = reading.next;
        reading.next += 1;
        let clip = reading
            .voice
            .as_ref()
            .zip(reading.sentences.get(index))
            .map(|(voice, text)| engine.speak(voice, text).and_then(buffer));
        match clip {
            Some(Ok(source)) => {
                sink.append(source);
                reading.queued.push_back(index);
            }
            Some(Err(error)) => {
                reset(sink, reading);
                return events.send_blocking(Event::Failed(error)).is_ok();
            }
            None => {}
        }
    }
    let heard = audible(&reading.queued, sink.len());
    if heard.is_some() && heard != reading.reported {
        reading.reported = heard;
        if let Some(index) = heard {
            if events.send_blocking(Event::Started(index)).is_err() {
                return false;
            }
        }
    }
    if sink.empty() && reading.next >= reading.sentences.len() {
        *reading = Reading::default();
        return events.send_blocking(Event::Finished).is_ok();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_becomes_a_mono_source_at_full_scale() {
        let source = buffer(Clip {
            sample_rate: 22_050,
            samples: vec![i16::MIN, 0, 16_384],
        })
        .unwrap();
        assert_eq!(rodio::Source::channels(&source).get(), 1);
        assert_eq!(rodio::Source::sample_rate(&source).get(), 22_050);
        assert_eq!(source.collect::<Vec<_>>(), [-1.0, 0.0, 0.5]);
    }

    #[test]
    fn a_clip_without_a_sample_rate_is_an_error() {
        let clip = Clip {
            sample_rate: 0,
            samples: vec![0],
        };
        assert!(buffer(clip).is_err());
    }

    #[test]
    fn the_audible_sentence_follows_the_player_queue() {
        let queued: VecDeque<usize> = [3, 4, 5].into();
        assert_eq!(audible(&queued, 3), Some(3));
        assert_eq!(audible(&queued, 2), Some(4));
        assert_eq!(audible(&queued, 1), Some(5));
        assert_eq!(audible(&queued, 0), None);
        assert_eq!(audible(&queued, 4), None);
        assert_eq!(audible(&VecDeque::new(), 0), None);
    }
}
