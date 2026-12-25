//! One session with the server, from `INIT` to `QUIT` or the end of the input.

use std::io::{self, BufRead, Write};

use crate::backend::Backend;
use crate::input::{Block, Input};
use crate::playback::Player;
use crate::protocol::{self, Command, Interrupt, MessageKind, SettingsKind};
use crate::reply::{self, Replies};
use crate::settings::Settings;
use crate::voices::matches_language;
use crate::{utterance, MAX_INPUT_BYTES};

/// Whether the session goes on after a command.
#[derive(PartialEq, Eq)]
enum Flow {
    Continue,
    End,
}

struct Session<B, W> {
    backend: B,
    settings: Settings,
    input: Input,
    replies: Replies<W>,
}

/// Serves the module protocol until the server quits or closes `input`.
///
/// Reads `input` on its own thread, which can outlive the call while it waits for a line. Fails on
/// a read or write error, and when the first line is not `INIT`. A backend that cannot start is
/// reported to the server and is not an error here.
pub fn run<B: Backend>(
    backend: B,
    input: impl BufRead + Send + 'static,
    output: impl Write,
) -> io::Result<()> {
    let mut session = Session {
        backend,
        settings: Settings::default(),
        input: Input::spawn(input)?,
        replies: Replies::new(output),
    };
    let mut flow = session.init()?;
    while flow == Flow::Continue {
        flow = match session.input.next_command()? {
            Some(command) => session.answer(command)?,
            None => Flow::End,
        };
    }
    Ok(())
}

impl<B: Backend, W: Write> Session<B, W> {
    fn init(&mut self) -> io::Result<Flow> {
        if self.input.next_command()? != Some(Command::Init) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "server did not start with INIT",
            ));
        }
        let (code, status, message, flow) = match self.backend.init() {
            Ok(message) => ("299", "OK LOADED SUCCESSFULLY", message, Flow::Continue),
            Err(message) => ("399", "ERR CANT INIT MODULE", message, Flow::End),
        };
        self.replies.line(&format!("{code}-{message}"))?;
        self.replies.line(&format!("{code} {status}"))?;
        Ok(flow)
    }

    fn answer(&mut self, command: Command) -> io::Result<Flow> {
        match command {
            Command::Speak(kind) => return self.speak(kind),
            Command::Settings(kind) => return self.change_settings(kind),
            Command::Interrupt(Interrupt::Quit) => {
                self.replies.line(reply::QUIT)?;
                return Ok(Flow::End);
            }
            Command::Interrupt(Interrupt::Stop | Interrupt::Pause) => {}
            Command::ListVoices { language, variant } => {
                self.list_voices(language.as_deref(), variant.as_deref())?;
            }
            Command::Debug(request) => self.replies.line(reply::debugging(request))?,
            Command::Init | Command::Unknown => self.replies.line(reply::UNKNOWN_COMMAND)?,
        }
        Ok(Flow::Continue)
    }

    fn speak(&mut self, kind: MessageKind) -> io::Result<Flow> {
        self.replies.line(reply::RECEIVING_MESSAGE)?;
        let Some(block) = self.input.next_block()? else {
            return Ok(Flow::End);
        };
        let player = Player::new(&mut self.input, &mut self.replies);
        let Block::Lines(lines) = block else {
            let too_long = || format!("message is over {MAX_INPUT_BYTES} bytes");
            player.fail(&self.backend.unavailable().unwrap_or_else(too_long))?;
            return Ok(Flow::Continue);
        };
        match utterance::from_message(kind, &lines) {
            Ok(utterances) => player.play(&mut self.backend, &self.settings, &utterances)?,
            Err(refusal) => self.replies.line(refusal)?,
        }
        Ok(Flow::Continue)
    }

    /// Applies every valid line of the block. The last invalid line decides the reply.
    fn change_settings(&mut self, kind: SettingsKind) -> io::Result<Flow> {
        self.replies.line(reply::receiving_settings(kind))?;
        let refusal = match self.input.next_block()? {
            None => return Ok(Flow::End),
            Some(Block::TooLong) => Some(reply::BAD_SYNTAX),
            Some(Block::Lines(lines)) => lines.iter().fold(None, |last, line| {
                self.change_setting(kind, line).err().or(last)
            }),
        };
        let answer = refusal.unwrap_or_else(|| reply::settings_received(kind));
        self.replies.line(answer)?;
        Ok(Flow::Continue)
    }

    fn change_setting(&mut self, kind: SettingsKind, line: &str) -> Result<(), &'static str> {
        let (name, value) = protocol::parse_assignment(line).ok_or(reply::BAD_SYNTAX)?;
        let accepted = match kind {
            SettingsKind::Speech => self.settings.apply(name, value),
            SettingsKind::Audio => (name, value) == ("audio_output_method", "server"),
            SettingsKind::LogLevel => name == "log_level" && value.parse::<i32>().is_ok(),
        };
        accepted.then_some(()).ok_or(reply::BAD_PARAMETER)
    }

    fn list_voices(&mut self, language: Option<&str>, variant: Option<&str>) -> io::Result<()> {
        let mut voices = self.backend.voices();
        voices.retain(|voice| {
            language.is_none_or(|wanted| matches_language(wanted, &voice.language))
                && variant.is_none_or(|wanted| wanted.eq_ignore_ascii_case(&voice.variant))
        });
        for voice in &voices {
            let (name, language, variant) = (&voice.name, &voice.language, &voice.variant);
            self.replies
                .line(&format!("200-{name}\t{language}\t{variant}"))?;
        }
        self.replies.line(if voices.is_empty() {
            reply::NO_VOICES
        } else {
            reply::VOICES_SENT
        })
    }
}
