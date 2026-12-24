use super::*;

#[cfg(feature = "tashkeel")]
#[test]
fn should_diacritize_true_for_arabic_language_by_default() {
    assert!(should_diacritize("ar", None));
}

#[cfg(feature = "tashkeel")]
#[test]
fn should_diacritize_false_for_non_arabic_language() {
    assert!(!should_diacritize("en-us", None));
}

#[cfg(feature = "tashkeel")]
#[test]
fn should_diacritize_false_for_arabic_language_when_explicitly_disabled() {
    assert!(!should_diacritize("ar", Some(false)));
}

#[cfg(feature = "tashkeel")]
#[test]
fn should_diacritize_true_for_arabic_language_when_explicitly_enabled() {
    assert!(should_diacritize("ar", Some(true)));
}

#[cfg(not(feature = "tashkeel"))]
#[test]
fn should_diacritize_always_false_when_tashkeel_disabled() {
    assert!(!should_diacritize("ar", None));
    assert!(!should_diacritize("ar", Some(true)));
}

#[test]
fn py_dengjen_error_wraps_the_original_error_unchanged() {
    let original = DengjenError::OperationError("boom".to_string());
    let wrapped = PyDengjenError::from(original);
    assert!(matches!(wrapped.0, DengjenError::OperationError(ref s) if s == "boom"));
}

#[test]
fn py_dengjen_error_preserves_variant_across_each_error_kind() {
    let cases = [
        DengjenError::FailedToLoadResource("a".to_string()),
        DengjenError::PhonemizationError("b".to_string()),
        DengjenError::InferenceError("c".to_string()),
        DengjenError::InvalidConfiguration("d".to_string()),
        DengjenError::UnsupportedOperation("e".to_string()),
        DengjenError::OperationError("f".to_string()),
    ];
    for original in cases {
        let expected = original.to_string();
        let wrapped = PyDengjenError::from(original);
        assert_eq!(wrapped.0.to_string(), expected);
    }
}

#[test]
fn an_exception_message_names_its_cause_once() {
    for message in ["cannot read `a`", "cannot read `a`: denied"] {
        let error = DengjenError::FailedToLoadResource(message.into())
            .with_source(std::io::Error::other("denied"));
        assert_eq!(
            exception_message(&error),
            "Failed to load resource: cannot read `a`: denied"
        );
    }
}
