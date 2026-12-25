//! The speech settings and their engine scales.

use std::ops::RangeInclusive;

const LEVELS: RangeInclusive<i32> = -100..=100;
const CLEARED: &str = "NULL";

/// The speech settings the server last sent. Rate, pitch and volume are in -100..=100.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub rate: i32,
    pub pitch: i32,
    pub volume: i32,
    pub language: Option<String>,
    pub synthesis_voice: Option<String>,
}

impl Settings {
    /// Engine rate in 0..=100, or `None` at the neutral setting.
    pub fn engine_rate(&self) -> Option<u8> {
        engine_level(self.rate, 10.0, if self.rate < 0 { 0.1 } else { 0.4 })
    }

    /// Engine pitch in 0..=100, or `None` at the neutral setting.
    pub fn engine_pitch(&self) -> Option<u8> {
        engine_level(self.pitch, 50.0, 0.5)
    }

    /// Engine volume in 0..=100, or `None` at full volume. Settings above zero mean full volume.
    pub fn engine_volume(&self) -> Option<u8> {
        engine_level(self.volume.min(0), 100.0, 1.0)
    }

    /// Stores one setting. Returns `false`, and changes nothing, when the name is unknown or the
    /// value is out of range. Settings the engine has no use for are accepted and dropped.
    pub(crate) fn apply(&mut self, name: &str, value: &str) -> bool {
        match name {
            "rate" => store_level(&mut self.rate, value),
            "pitch" => store_level(&mut self.pitch, value),
            "volume" => store_level(&mut self.volume, value),
            "pitch_range" => level(value).is_some(),
            "language" => store_name(&mut self.language, value),
            "synthesis_voice" => store_name(&mut self.synthesis_voice, value),
            "punctuation_mode" | "spelling_mode" | "cap_let_recogn" | "voice" => true,
            _ => false,
        }
    }
}

fn engine_level(setting: i32, neutral: f32, slope: f32) -> Option<u8> {
    let scaled = (neutral + setting as f32 * slope).round();
    (setting != 0).then_some(scaled.clamp(0.0, 100.0) as u8)
}

fn level(value: &str) -> Option<i32> {
    value.parse().ok().filter(|level| LEVELS.contains(level))
}

fn store_level(slot: &mut i32, value: &str) -> bool {
    level(value).map(|level| *slot = level).is_some()
}

fn store_name(slot: &mut Option<String>, value: &str) -> bool {
    *slot = (value != CLEARED).then(|| value.to_owned());
    true
}
