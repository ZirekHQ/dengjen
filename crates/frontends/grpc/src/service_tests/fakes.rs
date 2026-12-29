//! Fake models for the in-process service tests.
use dengjen_tts_core::{
    Audio, AudioInfo, AudioStreamIterator, CancellationToken, DengjenAudioResult, DengjenError,
    DengjenModel, DengjenResult, Phonemes, SynthesisConfig, UnknownSymbol,
};
use dengjen_tts_piper::PiperSynthesisConfig;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn info(rate: u32) -> AudioInfo {
    AudioInfo {
        sample_rate: rate as _,
        num_channels: 1,
        sample_width: 2,
    }
}

pub struct FakeModel {
    pub speakers: HashMap<i64, String>,
}

impl DengjenModel for FakeModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(22050))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Ok(Audio::new(Default::default(), 22050, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(
            SynthesisConfig::from(&PiperSynthesisConfig::default()),
        ))
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(
            SynthesisConfig::from(&PiperSynthesisConfig::default()),
        ))
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(Some("en-US".to_string()))
    }
    fn supports_streaming_output(&self) -> bool {
        true
    }
}

pub struct ConfigurableModel {
    pub speakers: HashMap<i64, String>,
    pub config: Mutex<SynthesisConfig>,
}

impl DengjenModel for ConfigurableModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(22050))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Ok(Audio::new(Default::default(), 22050, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(self.config.lock().unwrap().clone()))
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(Some(self.config.lock().unwrap().clone()))
    }
    fn set_fallback_synthesis_config(&self, c: &SynthesisConfig) -> DengjenResult<()> {
        *self.config.lock().unwrap() = c.clone();
        Ok(())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
}

pub struct ConfiglessModel {
    pub speakers: HashMap<i64, String>,
}

impl DengjenModel for ConfiglessModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(24000))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Ok(Audio::new(Default::default(), 24000, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
    fn get_speakers(&self) -> DengjenResult<Option<&HashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
}

/// Every sentence fails with an inference error whose cause carries `detail`.
pub struct FailingModel {
    pub detail: String,
}

impl FailingModel {
    fn failure(&self) -> DengjenError {
        DengjenError::InferenceError("Inference failed".to_string())
            .with_source(std::io::Error::other(self.detail.clone()))
    }
}

impl DengjenModel for FailingModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(22050))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Err(self.failure())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        Err(self.failure())
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
}

/// Holds every synthesis call until `release` is set, so a test can keep a permit taken.
pub struct GatedModel {
    pub release: Arc<AtomicBool>,
}

impl DengjenModel for GatedModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(22050))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        for _ in 0..2000 {
            if self.release.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(Audio::new(Default::default(), 22050, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
}

/// Splits any text into [`Self::COUNT`] sentences, each a little slower to speak than to send,
/// and counts the ones it spoke. The first sentence waits for `release`.
pub struct ManySentences {
    pub release: Arc<AtomicBool>,
    pub spoken: Arc<AtomicUsize>,
}

impl ManySentences {
    pub const COUNT: usize = 200;
}

/// Knows the symbols `a`, `b` and space. Records every phoneme string it speaks and counts the
/// texts it phonemizes.
#[derive(Default)]
pub struct PhonemeModel {
    pub spoken: Arc<Mutex<Vec<String>>>,
    pub phonemized: Arc<AtomicUsize>,
}

impl DengjenModel for PhonemeModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(22050))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        self.phonemized.fetch_add(1, Ordering::SeqCst);
        Ok(Phonemes::from(vec!["fake".to_string()]))
    }
    fn unknown_phoneme(&self, phonemes: &str) -> DengjenResult<Option<UnknownSymbol>> {
        let unknown = phonemes.chars().find(|symbol| !"ab ".contains(*symbol));
        Ok(unknown.map(UnknownSymbol::Phoneme))
    }
    fn sound_set(&self) -> DengjenResult<Vec<String>> {
        Ok(vec!["a".to_string(), "b".to_string()])
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, phonemes: String) -> DengjenAudioResult {
        self.spoken.lock().unwrap().push(phonemes);
        Ok(Audio::new(vec![0.5; 4].into(), 22050, None))
    }
    fn stream_synthesis(
        &self,
        phonemes: String,
        _chunk_size: usize,
        _chunk_padding: usize,
        _cancel_token: CancellationToken,
    ) -> DengjenResult<AudioStreamIterator<'_>> {
        self.spoken.lock().unwrap().push(phonemes);
        Ok(Box::new(std::iter::once(Ok(vec![0.5; 4].into()))))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
}

impl DengjenModel for ManySentences {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(info(22050))
    }
    fn phonemize_text(&self, _text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec!["fake".to_string(); Self::COUNT]))
    }
    fn speak_batch(&self, _batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        Ok(Vec::new())
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        while !self.release.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        self.spoken.fetch_add(1, Ordering::SeqCst);
        Ok(Audio::new(Default::default(), 22050, None))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(None)
    }
    fn set_fallback_synthesis_config(&self, _c: &SynthesisConfig) -> DengjenResult<()> {
        Ok(())
    }
}
