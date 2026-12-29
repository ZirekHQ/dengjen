#![cfg(feature = "ort-providers")]
//! Sessions turn off busy-waiting in the ONNX Runtime thread pool. Own process.
use dengjen_core::session_builder;

#[tracing_test::traced_test]
#[test]
fn a_session_does_not_spin_idle_threads() {
    let not_a_model = session_builder().unwrap().commit_from_memory(b"no model");
    assert!(not_a_model.is_err());

    for option in [
        "session.intra_op.allow_spinning: 0",
        "session.inter_op.allow_spinning: 0",
    ] {
        assert!(
            logs_contain(option),
            "the session options log does not contain `{option}`"
        );
    }
}
