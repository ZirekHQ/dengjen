use crate::settings::Settings;

/// One installed voice as `LIST VOICES` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceInfo {
    pub name: String,
    pub language: String,
    pub variant: String,
}

/// Mono 16-bit samples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audio {
    pub sample_rate: u32,
    pub samples: Vec<i16>,
}

/// Audio in playing order. An error ends the message.
pub type Chunks<'a> = Box<dyn Iterator<Item = Result<Audio, String>> + 'a>;

/// What a session speaks with.
pub trait Backend {
    /// Prepares the backend. The message goes to the server either way; an error ends the session.
    fn init(&mut self) -> Result<String, String>;
    fn voices(&self) -> Vec<VoiceInfo>;
    /// Why no message can be spoken now, whatever its text.
    fn unavailable(&self) -> Option<String> {
        None
    }
    /// Starts synthesis and yields audio chunk by chunk, so playback can begin before the text ends.
    fn synthesize<'a>(&'a mut self, text: &str, settings: &Settings) -> Result<Chunks<'a>, String>;
}
