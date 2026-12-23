#![cfg(feature = "ort-providers")]
//! Pins RULE-167: `initialize` after `install_environment` fails. Own process.
use dengjen_core::{environment, initialize, install_environment, RuntimeSetup, RuntimeSetupError};

#[test]
fn rule167_initialize_after_install_is_already_initialized() {
    install_environment(ort::init().with_name("installed").build().unwrap()).unwrap();
    let installed = environment().unwrap() as *const _ as usize;

    let error = initialize(RuntimeSetup::new("late")).unwrap_err();
    assert!(
        matches!(error, RuntimeSetupError::AlreadyInitialized),
        "{error:?}"
    );
    assert_eq!(environment().unwrap() as *const _ as usize, installed);
}
