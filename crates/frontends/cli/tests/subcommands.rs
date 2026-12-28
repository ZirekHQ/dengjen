use std::process::Command;

fn dengjen() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dengjen"))
}

#[test]
fn bare_config_path_is_rejected_with_a_speak_hint() {
    let output = dengjen().arg("model.onnx.json").output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("tip:") && stderr.contains("speak"),
        "{stderr}"
    );
}

#[test]
fn speak_escapes_config_text_that_can_drive_the_terminal() {
    let voice = tempfile::tempdir().unwrap();
    let config = voice.path().join("voice.json");
    std::fs::write(
        &config,
        r#"{"model_type": "a\u001b[2J\u001b]0;t\u0007\rb\u202ec"}"#,
    )
    .unwrap();

    let output = dengjen().arg("speak").arg(&config).output().unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(r"`a\u{1b}[2J\u{1b}]0;t\u{7}\rb\u{202e}c`"),
        "{stderr:?}"
    );
    let raw = |c: char| (c.is_control() && c != '\n') || c == '\u{202e}';
    assert!(!stderr.contains(raw), "{stderr:?}");
}

#[test]
fn speak_escapes_config_text_in_its_log() {
    let voice = tempfile::tempdir().unwrap();
    let config = voice.path().join("voice.json");
    std::fs::write(
        &config,
        r#"{"model_type": "kokoro", "model_path": "../a\u001b[2J\nforged\u202ec", "voices_dir": "v",
            "vocab_path": "v.json", "sample_rate": 24000, "voices": ["af"]}"#,
    )
    .unwrap();

    let output = dengjen()
        .arg("speak")
        .arg(&config)
        .env("DENGJEN_LOG", "error")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let escaped = r"`../a\u{1b}[2J\nforged\u{202e}c`";
    let (error, log): (Vec<_>, Vec<_>) = stderr
        .lines()
        .filter(|line| line.contains(escaped))
        .partition(|line| line.starts_with("error: "));
    assert_eq!((error.len(), log.len()), (1, 1), "{stderr:?}");
    assert!(
        log[0].contains("ERROR") && log[0].contains("error="),
        "{stderr:?}"
    );
    let raw = |c: char| (c.is_control() && c != '\n') || c == '\u{202e}';
    assert!(!stderr.contains(raw), "{stderr:?}");
}

#[test]
fn help_lists_speak_and_voices() {
    let output = dengjen().arg("--help").output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("speak") && stdout.contains("voices"),
        "{stdout}"
    );
}

#[test]
fn a_mistyped_subcommand_gets_no_synthesis_tip() {
    let output = dengjen().arg("voice").output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("tip: synthesis moved"), "{stderr}");
}
