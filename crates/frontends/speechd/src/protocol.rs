//! The command lines Speech Dispatcher sends.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MessageKind {
    Text,
    Char,
    Key,
    SoundIcon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsKind {
    Speech,
    Audio,
    LogLevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Debugging {
    On,
    Off,
    Malformed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interrupt {
    Stop,
    Pause,
    Quit,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Init,
    Speak(MessageKind),
    Settings(SettingsKind),
    ListVoices {
        language: Option<String>,
        variant: Option<String>,
    },
    Debug(Debugging),
    Interrupt(Interrupt),
    Unknown,
}

impl Command {
    pub(crate) fn parse(line: &str) -> Self {
        match line {
            "INIT" => Self::Init,
            "SPEAK" => Self::Speak(MessageKind::Text),
            "CHAR" => Self::Speak(MessageKind::Char),
            "KEY" => Self::Speak(MessageKind::Key),
            "SOUND_ICON" => Self::Speak(MessageKind::SoundIcon),
            "SET" => Self::Settings(SettingsKind::Speech),
            "AUDIO" => Self::Settings(SettingsKind::Audio),
            "LOGLEVEL" => Self::Settings(SettingsKind::LogLevel),
            "STOP" => Self::Interrupt(Interrupt::Stop),
            "PAUSE" => Self::Interrupt(Interrupt::Pause),
            "QUIT" => Self::Interrupt(Interrupt::Quit),
            _ => Self::parse_words(line),
        }
    }

    fn parse_words(line: &str) -> Self {
        if line.starts_with("DEBUG") {
            return Self::Debug(debugging(line));
        }
        if !line.starts_with("LIST VOICES") {
            return Self::Unknown;
        }
        let mut words = line.split_whitespace().skip(2).map(str::to_owned);
        Self::ListVoices {
            language: words.next(),
            variant: words.next(),
        }
    }

    /// Whether a data block follows this command.
    pub(crate) fn opens_block(&self) -> bool {
        matches!(self, Self::Speak(_) | Self::Settings(_))
    }
}

fn debugging(line: &str) -> Debugging {
    let mut words = line.split_whitespace().skip(1);
    match (words.next(), words.next()) {
        (Some("ON"), Some(_)) => Debugging::On,
        (Some("OFF"), _) => Debugging::Off,
        _ => Debugging::Malformed,
    }
}

/// Splits `name=value` at the first `=`. Both sides must hold something.
pub(crate) fn parse_assignment(line: &str) -> Option<(&str, &str)> {
    line.split_once('=')
        .filter(|(name, value)| !name.is_empty() && !value.is_empty())
}
