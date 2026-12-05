use super::*;
use dengjen_tts_core::{AudioSamples, DengjenAudioResult, DengjenResult, Phonemes};
use dengjen_tts_piper::PiperSynthesisConfig;
use std::collections::HashMap as StdHashMap;
use std::sync::Mutex;

// Round-tripping through `PiperSynthesisConfig` (a closed, fixed-field struct) would
// silently drop anything `set_parameters` adds beyond its three known scale fields, so
// the fallback config is kept as the generic `SynthesisConfig` instead.
struct FakeModel {
    speakers: StdHashMap<i64, String>,
    fallback_config: Mutex<Option<SynthesisConfig>>,
}

impl FakeModel {
    fn with_one_speaker() -> Self {
        Self::with_speakers(&[(0, "alice")])
    }

    fn with_speakers(speakers: &[(i64, &str)]) -> Self {
        let speakers = speakers
            .iter()
            .map(|(id, name)| (*id, name.to_string()))
            .collect();
        Self {
            speakers,
            fallback_config: Mutex::new(Some(SynthesisConfig::from(&PiperSynthesisConfig {
                speaker: Some(0),
                noise_scale: 0.667,
                length_scale: 1.0,
                noise_w: 0.8,
            }))),
        }
    }

    /// A model whose fallback config has no speaker id set yet, but is
    /// still a valid `Piper` config — distinct from `with_no_config()`.
    fn with_speaker_unset() -> Self {
        Self {
            speakers: StdHashMap::from([(0, "alice".to_string())]),
            fallback_config: Mutex::new(Some(SynthesisConfig::from(&PiperSynthesisConfig {
                speaker: None,
                noise_scale: 0.667,
                length_scale: 1.0,
                noise_w: 0.8,
            }))),
        }
    }

    /// A model with no synthesis config at all, as opposed to a `Piper` config
    /// that simply has no speaker set. Keeps a speaker table so `set_speaker`'s
    /// name-to-id lookup succeeds and the test exercises the config-write failure,
    /// not a lookup miss.
    fn with_no_config() -> Self {
        Self {
            speakers: StdHashMap::from([(0, "alice".to_string())]),
            fallback_config: Mutex::new(None),
        }
    }
}

impl DengjenModel for FakeModel {
    fn audio_output_info(&self) -> DengjenResult<AudioInfo> {
        Ok(AudioInfo {
            sample_rate: 22050,
            num_channels: 1,
            sample_width: 2,
        })
    }
    fn phonemize_text(&self, text: &str) -> DengjenResult<Phonemes> {
        Ok(Phonemes::from(vec![text.to_string()]))
    }
    fn speak_batch(&self, phoneme_batches: Vec<String>) -> DengjenResult<Vec<Audio>> {
        phoneme_batches
            .into_iter()
            .map(|p| self.speak_one_sentence(p))
            .collect()
    }
    fn speak_one_sentence(&self, _phonemes: String) -> DengjenAudioResult {
        // Above the synth pipeline's trailing-silence trim threshold, else
        // this stub gets trimmed away to nothing.
        Ok(Audio::new(
            AudioSamples::new(vec![0.5; 100]),
            22050,
            Some(1.5),
        ))
    }
    fn get_default_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(self.fallback_config.lock().unwrap().clone())
    }
    fn get_fallback_synthesis_config(&self) -> DengjenResult<Option<SynthesisConfig>> {
        Ok(self.fallback_config.lock().unwrap().clone())
    }
    fn set_fallback_synthesis_config(&self, c: &SynthesisConfig) -> DengjenResult<()> {
        *self.fallback_config.lock().unwrap() = Some(c.clone());
        Ok(())
    }
    fn get_language(&self) -> DengjenResult<Option<String>> {
        Ok(Some("en-us".to_string()))
    }
    fn get_speakers(&self) -> DengjenResult<Option<&StdHashMap<i64, String>>> {
        Ok(Some(&self.speakers))
    }
}

fn fake_piper_model() -> PiperModel {
    PiperModel(Arc::new(FakeModel::with_one_speaker()))
}

#[test]
fn load_voice_errors_on_a_missing_config_path() {
    let path = std::path::Path::new("/nonexistent-dengjen-python-load-voice-test.json");
    assert!(load_voice(path).is_err());
}

fn write_temp_config(dir: &std::path::Path, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn load_voice_routes_kokoro_model_type_toward_the_kokoro_loader() {
    let dir = std::env::temp_dir().join("dengjen_python_load_voice_test_kokoro");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "kokoro"}"#);
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete Kokoro config"),
    };
    assert!(
        err.contains("model_path"),
        "expected a Kokoro-loader error naming the missing `model_path` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_rejects_an_unknown_model_type_instead_of_loading_as_piper() {
    let dir = std::env::temp_dir().join(format!(
        "dengjen_python_load_voice_test_unknown_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "bark"}"#);
    let err = match load_voice(&path) {
        Err(e) => e,
        Ok(_) => panic!("expected an error for an unknown model_type"),
    };
    assert!(matches!(err, DengjenError::InvalidConfiguration(_)));
    assert!(err.to_string().contains("bark"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_routes_melotts_model_type_toward_the_melotts_loader() {
    let dir = std::env::temp_dir().join("dengjen_python_load_voice_test_melotts");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(
        &dir,
        "config.json",
        r#"{"model_type": "melotts", "audio": {"sample_rate": 24000}}"#,
    );
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete MeloTTS config"),
    };
    assert!(
        err.contains("phonemizer"),
        "expected a MeloTTS-loader error naming the missing `phonemizer` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn load_voice_routes_vits_model_type_toward_the_piper_loader() {
    let dir = std::env::temp_dir().join("dengjen_python_load_voice_test_vits");
    std::fs::create_dir_all(&dir).unwrap();

    let path = write_temp_config(&dir, "config.json", r#"{"model_type": "vits"}"#);
    let err = match load_voice(&path) {
        Err(e) => format!("{}{}", e, e.cause_chain()),
        Ok(_) => panic!("expected an error for an incomplete VITS config"),
    };
    assert!(
        err.contains("audio"),
        "expected a Piper-loader error naming the missing `audio` field, got: {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn piper_model_get_speaker_resolves_id_to_name() {
    let model = fake_piper_model();
    assert_eq!(model.get_speaker().unwrap(), Some("alice".to_string()));
}

#[test]
fn piper_model_set_speaker_updates_the_fallback_config_by_name() {
    let model = PiperModel(Arc::new(FakeModel::with_speakers(&[
        (0, "alice"),
        (1, "bob"),
    ])));
    assert_eq!(model.get_speaker().unwrap(), Some("alice".to_string()));
    model.set_speaker("bob".to_string()).unwrap();
    assert_eq!(model.get_speaker().unwrap(), Some("bob".to_string()));
}

#[test]
fn piper_model_set_speaker_errors_for_an_unknown_name() {
    let model = fake_piper_model();
    let result = model.set_speaker("nobody".to_string());
    assert!(result.is_err());
}

#[test]
fn piper_model_set_speaker_preserves_generic_parameters_set_earlier() {
    let model = PiperModel(Arc::new(FakeModel::with_speakers(&[
        (0, "alice"),
        (1, "bob"),
    ])));
    let mut parameters = HashMap::new();
    parameters.insert("custom_knob".to_string(), 1.25);
    model.set_parameters(parameters).unwrap();
    model.set_speaker("bob".to_string()).unwrap();
    let result = model.get_parameters().unwrap();
    assert_eq!(result.get("custom_knob"), Some(&1.25));
}

#[test]
fn piper_model_get_and_set_scales_round_trip() {
    let model = fake_piper_model();
    model.set_scales(0.9, 0.5, 0.7).unwrap();
    let scales = model.get_scales().unwrap();
    assert_eq!(scales.length_scale, 0.9);
    assert_eq!(scales.noise_scale, 0.5);
    assert_eq!(scales.noise_w, 0.7);
}

#[test]
fn piper_model_set_scales_preserves_generic_parameters_set_earlier() {
    let model = PiperModel(Arc::new(FakeModel::with_one_speaker()));
    let mut parameters = HashMap::new();
    parameters.insert("custom_knob".to_string(), 1.25);
    model.set_parameters(parameters).unwrap();
    model.set_scales(0.9, 0.5, 0.7).unwrap();
    let result = model.get_parameters().unwrap();
    assert_eq!(result.get("custom_knob"), Some(&1.25));
}

#[test]
fn set_parameters_merges_into_the_fallback_config() {
    let model = PiperModel(Arc::new(FakeModel::with_one_speaker()));
    let mut parameters = HashMap::new();
    parameters.insert("custom_knob".to_string(), 1.25);
    model.set_parameters(parameters).unwrap();
    let raw = model.0.get_fallback_synthesis_config().unwrap().unwrap();
    assert_eq!(raw.parameters.get("custom_knob"), Some(&1.25));
}

#[test]
fn get_parameters_reads_a_value_set_via_set_parameters() {
    let model = PiperModel(Arc::new(FakeModel::with_one_speaker()));
    let mut parameters = HashMap::new();
    parameters.insert("custom_knob".to_string(), 1.25);
    model.set_parameters(parameters).unwrap();
    let result = model.get_parameters().unwrap();
    assert_eq!(result.get("custom_knob"), Some(&1.25));
}

#[test]
fn get_parameters_returns_an_empty_dict_for_a_configless_backend() {
    let model = PiperModel(Arc::new(FakeModel::with_no_config()));
    let result = model.get_parameters().unwrap();
    assert!(result.is_empty());
}

#[test]
fn piper_model_get_speaker_returns_none_for_a_piper_config_with_no_speaker_set() {
    let model = PiperModel(Arc::new(FakeModel::with_speaker_unset()));
    assert_eq!(model.get_speaker().unwrap(), None);
}

#[test]
fn piper_model_get_speaker_returns_none_when_there_is_no_synthesis_config() {
    let model = PiperModel(Arc::new(FakeModel::with_no_config()));
    assert_eq!(model.get_speaker().unwrap(), None);
}

#[test]
fn piper_model_get_scales_errors_when_there_is_no_synthesis_config() {
    let model = PiperModel(Arc::new(FakeModel::with_no_config()));
    assert!(model.get_scales().is_err());
}

#[test]
fn piper_model_set_scales_errors_when_there_is_no_synthesis_config() {
    let model = PiperModel(Arc::new(FakeModel::with_no_config()));
    assert!(model.set_scales(0.9, 0.5, 0.7).is_err());
}

#[test]
fn piper_model_set_speaker_errors_when_there_is_no_synthesis_config() {
    let model = PiperModel(Arc::new(FakeModel::with_no_config()));
    assert!(model.set_speaker("alice".to_string()).is_err());
}

fn fake_dengjen() -> Dengjen {
    let piper_model = fake_piper_model();
    Dengjen::with_piper(&piper_model).unwrap()
}

#[test]
fn dengjen_with_piper_succeeds_for_a_valid_model() {
    let _ = fake_dengjen();
}

#[test]
fn dengjen_language_delegates_to_the_model() {
    let dengjen = fake_dengjen();
    assert_eq!(dengjen.language().unwrap(), Some("en-us".to_string()));
}

#[test]
fn dengjen_speakers_delegates_to_the_model() {
    let dengjen = fake_dengjen();
    let speakers = dengjen.speakers().unwrap().unwrap();
    assert_eq!(speakers.get(&0), Some(&"alice".to_string()));
}

#[test]
fn dengjen_get_audio_output_info_delegates_to_the_model() {
    let dengjen = fake_dengjen();
    let info = dengjen.get_audio_output_info().unwrap();
    assert_eq!(info.get_sample_rate(), 22050);
}

#[test]
fn dengjen_synthesize_lazy_produces_a_stream_whose_inner_iterator_yields_the_fake_models_audio() {
    let dengjen = fake_dengjen();
    let mut stream = dengjen.synthesize_lazy("hello".to_string(), None).unwrap();
    let first = stream.0.next().unwrap().unwrap();
    assert_eq!(first.into_vec().len(), 100);
    assert!(stream.0.next().is_none());
}

#[test]
fn dengjen_synthesize_parallel_produces_a_stream_whose_inner_iterator_yields_the_fake_models_audio()
{
    let dengjen = fake_dengjen();
    let mut stream = dengjen
        .synthesize_parallel("hello".to_string(), None)
        .unwrap();
    let first = stream.0.next().unwrap().unwrap();
    assert_eq!(first.into_vec().len(), 100);
    assert!(stream.0.next().is_none());
}

#[test]
fn dengjen_synthesize_batched_produces_a_stream_whose_inner_iterator_yields_the_fake_models_audio()
{
    let dengjen = fake_dengjen();
    let mut stream = dengjen
        .synthesize_batched("hello".to_string(), None, Some(1))
        .unwrap();
    let first = stream.0.next().unwrap().unwrap();
    assert_eq!(first.into_vec().len(), 100);
    assert!(stream.0.next().is_none());
}

#[test]
fn dengjen_synthesize_batched_rejects_an_explicit_zero_batch_size() {
    let dengjen = fake_dengjen();
    let result = dengjen.synthesize_batched("hello".to_string(), None, Some(0));
    assert!(result.is_err());
}

#[test]
fn dengjen_synthesize_streamed_constructs_successfully() {
    let dengjen = fake_dengjen();
    let result = dengjen.synthesize_streamed("hello".to_string(), None, None, None);
    assert!(result.is_ok());
}

#[test]
fn dengjen_synthesize_defaults_to_the_lazy_strategy() {
    let dengjen = fake_dengjen();
    let mut via_synthesize = dengjen.synthesize("hello".to_string(), None).unwrap();
    let first = via_synthesize.0.next().unwrap().unwrap();
    assert_eq!(first.into_vec().len(), 100);
}

#[test]
fn dengjen_synthesize_to_file_writes_a_readable_wav() {
    let dengjen = fake_dengjen();
    let dir = std::env::temp_dir().join(format!("dengjen-python-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dengjen_synthesize_to_file_writes_a_readable_wav.wav");

    dengjen
        .synthesize_to_file(path.to_str().unwrap(), "hello".to_string(), None)
        .unwrap();

    assert!(path.exists());
    std::fs::remove_file(&path).ok();
}
