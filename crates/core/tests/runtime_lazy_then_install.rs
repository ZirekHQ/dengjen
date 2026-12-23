#![cfg(feature = "ort-providers")]
//! Pins RULE-167: install after lazy creation cannot replace the default. Own process.
//! ort refuses a second environment build; see `runtime_install_twice.rs`.
use dengjen_core::{environment, install_environment};

#[test]
fn rule167_install_after_lazy_default_cannot_replace_the_default() {
    let lazy = environment().unwrap() as *const _ as usize;

    match ort::init().with_name("late").build() {
        Ok(late) => {
            let error = install_environment(late).unwrap_err();
            assert!(
                error.to_string().contains("already initialized"),
                "unexpected message: {error}"
            );
        }
        Err(error) => assert!(
            error
                .to_string()
                .contains("only one environment is allowed per process"),
            "unexpected message: {error}"
        ),
    }

    assert_eq!(environment().unwrap() as *const _ as usize, lazy);
}
