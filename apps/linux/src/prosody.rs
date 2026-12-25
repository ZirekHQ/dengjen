//! Maps the speed and pitch sliders onto the engine's 0..=100 scales. Each slider
//! step multiplies the voice's own speed or pitch by a fixed share; 0 keeps the voice's value.

use std::ops::RangeInclusive;

/// The lowest slider value; 0 is the voice's own setting.
pub const SLIDER_MIN: f64 = -100.0;
/// The highest slider value.
pub const SLIDER_MAX: f64 = 100.0;

/// The speed factor at [`SLIDER_MAX`]; [`SLIDER_MIN`] gives its inverse.
const SPEED_END: f64 = 2.0;
/// The pitch factor at [`SLIDER_MAX`]; [`SLIDER_MIN`] gives its inverse.
const PITCH_END: f64 = 1.5;

/// The multipliers the engine's 0..=100 rate and pitch scales span. They match the private
/// ranges in `dengjen-tts`, which maps a percent linearly onto them.
const ENGINE_SPEED: RangeInclusive<f64> = 0.5..=5.5;
const ENGINE_PITCH: RangeInclusive<f64> = 0.5..=1.5;

/// The slider value rounded and clamped to the slider, or `None` at its middle or for NaN.
fn step(slider: f64) -> Option<f64> {
    let value = slider.round().clamp(SLIDER_MIN, SLIDER_MAX);
    (value != 0.0 && !value.is_nan()).then_some(value)
}

fn factor(end: f64, slider: f64) -> f64 {
    end.powf(slider.round().clamp(SLIDER_MIN, SLIDER_MAX) / SLIDER_MAX)
}

/// The engine percent that gives the multiplier `factor` on `range`, rounded and clamped.
fn engine_percent(factor: f64, range: &RangeInclusive<f64>) -> u8 {
    let share = (factor - range.start()) / (range.end() - range.start());
    (share * 100.0).round().clamp(0.0, 100.0) as u8
}

/// The speed multiplier for the speed slider: half speed at its bottom, double at its top.
pub fn speed_factor(slider: f64) -> f64 {
    factor(SPEED_END, slider)
}

/// The pitch multiplier for the pitch slider: 2/3 at its bottom, 1.5 at its top.
pub fn pitch_factor(slider: f64) -> f64 {
    factor(PITCH_END, slider)
}

/// Engine rate for the speed slider, or `None` at the voice's own speed.
pub fn engine_rate(slider: f64) -> Option<u8> {
    step(slider).map(|value| engine_percent(speed_factor(value), &ENGINE_SPEED))
}

/// Engine pitch for the pitch slider, or `None` at the voice's own pitch.
pub fn engine_pitch(slider: f64) -> Option<u8> {
    step(slider).map(|value| engine_percent(pitch_factor(value), &ENGINE_PITCH))
}
