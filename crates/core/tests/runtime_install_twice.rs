#![cfg(feature = "ort-providers")]
//! Pins RULE-167: one environment per process, installed once. Own process.
//! ort may refuse to build a second environment; when it builds one,
//! `install_environment` must fail with "already initialized".
use dengjen_core::{environment, install_environment};

#[test]
fn rule167_second_install_cannot_replace_the_first_environment() {
    install_environment(ort::init().with_name("first").build().unwrap()).unwrap();
    let first = environment().unwrap() as *const _ as usize;

    match ort::init().with_name("second").build() {
        Ok(second) => {
            let error = install_environment(second).unwrap_err();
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

    assert_eq!(environment().unwrap() as *const _ as usize, first);
}
