#![cfg(feature = "ort-providers")]
//! Pins RULE-167 for `initialize`. Own process.
use dengjen_core::{
    environment, execution_providers, initialize, install_environment, session_builder,
    RuntimeSetup, RuntimeSetupError,
};

#[test]
fn rule167_initialize_succeeds_once_then_environment_is_stable_and_repeats_fail() {
    let setup = RuntimeSetup::new("dengjen-test").with_providers(execution_providers());
    initialize(setup).unwrap();

    let first = environment().unwrap() as *const _ as usize;
    assert_eq!(environment().unwrap() as *const _ as usize, first);
    assert!(session_builder().is_ok());

    let again = initialize(RuntimeSetup::new("other")).unwrap_err();
    assert!(
        matches!(again, RuntimeSetupError::AlreadyInitialized),
        "{again:?}"
    );
    assert!(again.to_string().contains("already initialized"), "{again}");
    let as_error: &dyn std::error::Error = &again;
    let _ = as_error;

    // ort may refuse to build a second environment at all; either outcome keeps the first.
    if let Ok(late) = ort::init().with_name("late").build() {
        let install = install_environment(late).unwrap_err();
        assert!(
            install.to_string().contains("already initialized"),
            "{install}"
        );
    }

    assert_eq!(environment().unwrap() as *const _ as usize, first);
}
