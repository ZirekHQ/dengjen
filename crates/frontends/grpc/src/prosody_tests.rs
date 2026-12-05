use super::*;

#[test]
fn output_config_from_prosody_is_none_when_no_prosody_was_sent() {
    assert!(output_config_from_prosody(None).unwrap().is_none());
}

#[test]
fn output_config_from_prosody_narrows_in_range_values() {
    let config = output_config_from_prosody(Some(grpc::ProsodyControls {
        rate: Some(50),
        volume: Some(100),
        pitch: Some(0),
        appended_silence_ms: Some(200),
    }))
    .unwrap()
    .unwrap();
    assert_eq!(config.rate, Some(50));
    assert_eq!(config.volume, Some(100));
    assert_eq!(config.pitch, Some(0));
    assert_eq!(config.appended_silence_ms, Some(200));
}

#[test]
fn output_config_from_prosody_rejects_a_value_above_u8_range_instead_of_wrapping() {
    let result = output_config_from_prosody(Some(grpc::ProsodyControls {
        rate: Some(300),
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    }));
    assert!(result.is_err());
}

#[test]
fn output_config_from_prosody_rejects_a_value_within_u8_range_but_above_the_documented_100() {
    let result = output_config_from_prosody(Some(grpc::ProsodyControls {
        rate: Some(101),
        volume: None,
        pitch: None,
        appended_silence_ms: None,
    }));
    assert!(result.is_err());
}
