//! A voice's descriptor and synthesis settings as the client sees them.

use crate::error::GrpcResult;
use crate::grpc;
use dengjen_tts_core::{DengjenModel, SynthesisConfig};
use dengjen_tts_piper::synth_config::{LENGTH_SCALE, NOISE_SCALE, NOISE_W};
use dengjen_tts_piper::PiperSynthesisConfig;
use std::collections::HashMap;

/// The speaker name reported for a voice's built-in default settings.
const DEFAULT_SPEAKER: &str = "Default";

const NAMED_SCALES: [&str; 3] = [LENGTH_SCALE, NOISE_SCALE, NOISE_W];

pub(crate) fn descriptor(
    voice_key: String,
    model: &dyn DengjenModel,
) -> GrpcResult<grpc::VoiceDescriptor> {
    let audio = model.audio_output_info()?;
    Ok(grpc::VoiceDescriptor {
        voice_key,
        speakers: model.get_speakers()?.cloned().unwrap_or_default(),
        language: model.get_language()?,
        synthesis_options: Some(default_settings(model)?),
        audio: Some(grpc::AudioFormat {
            sample_rate: audio.sample_rate as u32,
            num_channels: audio.num_channels as u32,
            sample_width: audio.sample_width as u32,
        }),
        supports_streaming_output: Some(model.supports_streaming_output()),
        quality: None,
        sound_set: model.sound_set()?,
    })
}

/// The voice's built-in settings; an unset speaker reads as [`DEFAULT_SPEAKER`].
fn default_settings(model: &dyn DengjenModel) -> GrpcResult<grpc::SynthesisSettings> {
    settings(
        model,
        model.get_default_synthesis_config()?.as_ref(),
        || Ok(Some(DEFAULT_SPEAKER.to_owned())),
    )
}

/// The settings the next synthesis uses; an unset speaker reads as speaker 0's name.
pub(crate) fn current_settings(model: &dyn DengjenModel) -> GrpcResult<grpc::SynthesisSettings> {
    settings(
        model,
        model.get_fallback_synthesis_config()?.as_ref(),
        || Ok(model.speaker_id_to_name(&0)?),
    )
}

/// Merges `requested` into the voice's current settings, for every client of the voice. A speaker
/// name the voice does not know is ignored, and a named scale wins over the same key in
/// `parameters`.
pub(crate) fn apply_settings(
    model: &dyn DengjenModel,
    requested: grpc::SynthesisSettings,
) -> GrpcResult<grpc::SynthesisSettings> {
    let mut config = model.get_fallback_synthesis_config()?.unwrap_or_default();
    if let Some(name) = &requested.speaker {
        if let Some(speaker) = model.speaker_name_to_id(name)? {
            config.speaker = Some(speaker);
        }
    }
    config.parameters.extend(requested.parameters);
    let scales = [
        (LENGTH_SCALE, requested.length_scale),
        (NOISE_SCALE, requested.noise_scale),
        (NOISE_W, requested.noise_w),
    ];
    config.parameters.extend(
        scales
            .into_iter()
            .filter_map(|(key, value)| value.map(|value| (key.to_owned(), value))),
    );
    model.set_fallback_synthesis_config(&config)?;
    current_settings(model)
}

/// A backend without a config reports no scales and no parameters. `unset_speaker` runs only when
/// the config names no speaker.
fn settings(
    model: &dyn DengjenModel,
    config: Option<&SynthesisConfig>,
    unset_speaker: impl FnOnce() -> GrpcResult<Option<String>>,
) -> GrpcResult<grpc::SynthesisSettings> {
    let speaker = match config.and_then(|config| config.speaker) {
        Some(id) => model.speaker_id_to_name(&id)?,
        None => unset_speaker()?,
    };
    let Some(config) = config else {
        return Ok(grpc::SynthesisSettings {
            speaker,
            ..Default::default()
        });
    };
    let piper = PiperSynthesisConfig::from(config);
    let scale_if_set = |key: &str, value: f32| config.parameters.contains_key(key).then_some(value);
    Ok(grpc::SynthesisSettings {
        speaker,
        length_scale: scale_if_set(LENGTH_SCALE, piper.length_scale),
        noise_scale: scale_if_set(NOISE_SCALE, piper.noise_scale),
        noise_w: scale_if_set(NOISE_W, piper.noise_w),
        parameters: other_parameters(&config.parameters),
    })
}

fn other_parameters(parameters: &HashMap<String, f32>) -> HashMap<String, f32> {
    parameters
        .iter()
        .filter(|(key, _)| !NAMED_SCALES.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), *value))
        .collect()
}
