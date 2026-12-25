// Each slider step changes the voice's own speed or pitch by a fixed share; 0 keeps the voice's
// own value. Speed spans 0.5x to 2x, pitch 2/3x to 1.5x.
use dengjen_gtk::prosody::{
    engine_pitch, engine_rate, pitch_factor, speed_factor, SLIDER_MAX, SLIDER_MIN,
};

fn close(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

#[test]
fn slider_limits_are_minus_and_plus_one_hundred() {
    assert_eq!(SLIDER_MIN, -100.0);
    assert_eq!(SLIDER_MAX, 100.0);
}

#[test]
fn neutral_slider_gives_none_for_rate_and_pitch() {
    for value in [0.0, -0.0, 0.4, -0.4, 0.49, -0.49] {
        assert_eq!(engine_rate(value), None, "rate {value}");
        assert_eq!(engine_pitch(value), None, "pitch {value}");
    }
}

#[test]
fn the_slider_ends_give_the_agreed_factors() {
    assert!(close(speed_factor(-100.0), 0.5));
    assert!(close(speed_factor(0.0), 1.0));
    assert!(close(speed_factor(100.0), 2.0));
    assert!(close(pitch_factor(-100.0), 2.0 / 3.0));
    assert!(close(pitch_factor(0.0), 1.0));
    assert!(close(pitch_factor(100.0), 1.5));
}

#[test]
fn each_step_changes_the_value_by_a_fixed_share() {
    let speed_step = speed_factor(10.0);
    let pitch_step = pitch_factor(10.0);
    for slider in (-100..=90).step_by(10).map(f64::from) {
        assert!(
            close(
                speed_factor(slider + 10.0) / speed_factor(slider),
                speed_step
            ),
            "speed {slider}"
        );
        assert!(
            close(
                pitch_factor(slider + 10.0) / pitch_factor(slider),
                pitch_step
            ),
            "pitch {slider}"
        );
    }
}

#[test]
fn opposite_steps_cancel() {
    for slider in [10.0, 35.0, 100.0] {
        assert!(close(speed_factor(slider) * speed_factor(-slider), 1.0));
        assert!(close(pitch_factor(slider) * pitch_factor(-slider), 1.0));
    }
}

// The engine scales are 0.5x..5.5x (speed) and 0.5x..1.5x (pitch) over 0..=100
#[test]
fn rate_exact_values() {
    let table: [(f64, Option<u8>); 10] = [
        (-100.0, Some(0)),
        (-50.0, Some(4)),
        (-10.0, Some(9)),
        (-1.0, Some(10)),
        (1.0, Some(10)),
        (10.0, Some(11)),
        (25.0, Some(14)),
        (50.0, Some(18)),
        (75.0, Some(24)),
        (100.0, Some(30)),
    ];
    for (slider, expected) in table {
        assert_eq!(engine_rate(slider), expected, "rate {slider}");
    }
}

#[test]
fn pitch_exact_values() {
    let table: [(f64, Option<u8>); 8] = [
        (-100.0, Some(17)),
        (-50.0, Some(32)),
        (-30.0, Some(39)),
        (-1.0, Some(50)),
        (1.0, Some(50)),
        (10.0, Some(54)),
        (50.0, Some(72)),
        (100.0, Some(100)),
    ];
    for (slider, expected) in table {
        assert_eq!(engine_pitch(slider), expected, "pitch {slider}");
    }
}

// The slider is rounded half away from zero before the zero test
#[test]
fn fractional_slider_values_round_half_away_from_zero() {
    assert_eq!(engine_rate(0.5), engine_rate(1.0));
    assert_eq!(engine_rate(-0.5), engine_rate(-1.0));
    assert_eq!(engine_rate(9.5), engine_rate(10.0));
    assert_eq!(engine_pitch(9.5), engine_pitch(10.0));
    assert_eq!(engine_pitch(-9.5), engine_pitch(-10.0));
}

#[test]
fn out_of_range_input_clamps_to_the_slider_ends() {
    for value in [150.0, 1e9, f64::INFINITY] {
        assert_eq!(engine_rate(value), Some(30), "rate {value}");
        assert_eq!(engine_pitch(value), Some(100), "pitch {value}");
    }
    for value in [-150.0, -1e9, f64::NEG_INFINITY] {
        assert_eq!(engine_rate(value), Some(0), "rate {value}");
        assert_eq!(engine_pitch(value), Some(17), "pitch {value}");
    }
}

#[test]
fn nan_slider_keeps_the_voice_value() {
    assert_eq!(engine_rate(f64::NAN), None);
    assert_eq!(engine_pitch(f64::NAN), None);
}
