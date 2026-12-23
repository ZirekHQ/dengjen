#![cfg(feature = "ort-providers")]
//! Pins RULE-167: a session registers each provider given to `initialize` once. Own process.
use dengjen_core::{initialize, session_builder, RuntimeSetup};

#[tracing_test::traced_test]
#[test]
fn rule167_a_session_registers_each_provider_once() {
    let providers = vec![ort::ep::CPU::default().build()];
    initialize(RuntimeSetup::new("once").with_providers(providers)).unwrap();

    let not_a_model = session_builder().unwrap().commit_from_memory(b"no model");
    assert!(not_a_model.is_err());

    logs_assert(|lines| {
        let registered = |line: &&&str| line.contains("Successfully registered `CPUExecution");
        match lines.iter().filter(registered).count() {
            1 => Ok(()),
            count => Err(format!("registered {count} times: {lines:#?}")),
        }
    });
}
