//! What the module writes back: status lines, index marks and escaped audio.

use std::io::{self, Write};

use crate::protocol::{Debugging, Interrupt, SettingsKind};

const ESCAPE: u8 = 0x7d;
const INVERT: u8 = 1 << 5;

pub(crate) const SPEAKING: &str = "200 OK SPEAKING";
pub(crate) const VOICES_SENT: &str = "200 OK VOICE LIST SENT";
pub(crate) const RECEIVING_MESSAGE: &str = "202 OK RECEIVING MESSAGE";
pub(crate) const QUIT: &str = "210 OK QUIT";
pub(crate) const UNKNOWN_COMMAND: &str = "300 ERR UNKNOWN COMMAND";
pub(crate) const CANT_SPEAK: &str = "301 ERROR CANT SPEAK";
pub(crate) const BAD_SYNTAX: &str = "302 ERROR BAD SYNTAX";
pub(crate) const BAD_PARAMETER: &str = "303 ERROR INVALID PARAMETER OR VALUE";
pub(crate) const NO_VOICES: &str = "304 CANT LIST VOICES";
pub(crate) const MULTIPLE_LINES: &str = "305 DATA MORE THAN ONE LINE";
pub(crate) const BEGIN: &str = "701 BEGIN";
pub(crate) const END: &str = "702 END";
pub(crate) const STOPPED: &str = "703 STOP";
const PAUSED: &str = "704 PAUSE";

pub(crate) fn receiving_settings(kind: SettingsKind) -> &'static str {
    match kind {
        SettingsKind::Speech => "203 OK RECEIVING SETTINGS",
        SettingsKind::Audio => "207 OK RECEIVING AUDIO SETTINGS",
        SettingsKind::LogLevel => "207 OK RECEIVING LOGLEVEL SETTINGS",
    }
}

pub(crate) fn settings_received(kind: SettingsKind) -> &'static str {
    match kind {
        SettingsKind::Speech => "203 OK SETTINGS RECEIVED",
        SettingsKind::Audio => "203 OK AUDIO INITIALIZED",
        SettingsKind::LogLevel => "203 OK LOGLEVEL SET",
    }
}

pub(crate) fn debugging(request: Debugging) -> &'static str {
    match request {
        Debugging::On => "200 OK DEBUGGING ON",
        Debugging::Off => "200 OK DEBUGGING OFF",
        Debugging::Malformed => BAD_SYNTAX,
    }
}

pub(crate) fn interrupted(interrupt: Interrupt) -> &'static str {
    match interrupt {
        Interrupt::Stop | Interrupt::Quit => STOPPED,
        Interrupt::Pause => PAUSED,
    }
}

/// Flushes every reply, because the server waits for each one before it sends more.
pub(crate) struct Replies<W> {
    output: W,
}

impl<W: Write> Replies<W> {
    pub(crate) fn new(output: W) -> Self {
        Self { output }
    }

    pub(crate) fn line(&mut self, text: &str) -> io::Result<()> {
        writeln!(self.output, "{text}")?;
        self.output.flush()
    }

    pub(crate) fn mark(&mut self, name: &str) -> io::Result<()> {
        self.line(&format!("700-{name}\n700 INDEX MARK"))
    }

    pub(crate) fn audio(&mut self, samples: &[i16], sample_rate: u32) -> io::Result<()> {
        self.output.write_all(&audio_frame(samples, sample_rate))?;
        self.output.flush()
    }
}

/// Little-endian mono PCM. Payload bytes that equal `\n` or the escape byte are escaped.
fn audio_frame(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let count = samples.len();
    let mut frame = format!(
        "705-bits=16\n705-num_channels=1\n705-sample_rate={sample_rate}\n705-num_samples={count}\n705-big_endian=0\n705-AUDIO\0"
    )
    .into_bytes();
    for byte in samples.iter().flat_map(|sample| sample.to_le_bytes()) {
        match byte {
            b'\n' | ESCAPE => frame.extend([ESCAPE, byte ^ INVERT]),
            _ => frame.push(byte),
        }
    }
    frame.extend(b"\n705 AUDIO\n");
    frame
}
