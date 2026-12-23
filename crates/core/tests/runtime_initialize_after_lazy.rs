#![cfg(feature = "ort-providers")]
//! Pins RULE-167: `initialize` after lazy default creation fails. Own process.
use dengjen_core::{environment, initialize, RuntimeSetup, RuntimeSetupError};

#[test]
fn rule167_initialize_after_lazy_default_is_already_initialized() {
    let lazy = environment().unwrap() as *const _ as usize;
    let error = initialize(RuntimeSetup::new("late")).unwrap_err();
    assert!(
        matches!(error, RuntimeSetupError::AlreadyInitialized),
        "{error:?}"
    );
    assert_eq!(environment().unwrap() as *const _ as usize, lazy);
}
