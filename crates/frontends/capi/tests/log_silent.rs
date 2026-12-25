//! Without a registered callback the library writes no output. Custom harness: the
//! parent re-runs itself as a child and checks that stdout and stderr stay empty.
use ffi_support::{ExternError, FfiStr};
use libdengjen::libdengjenLoadVoiceFromConfigPath;
use std::ffi::CString;
use std::process::{Command, ExitCode};

const CHILD: &str = "DENGJEN_LOG_SILENT_CHILD";

fn load_invalid_voice() -> ExitCode {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("voice.onnx.json");
    std::fs::write(&config, "{}").unwrap();
    let path = CString::new(config.to_str().unwrap()).unwrap();
    let mut error = ExternError::success();
    // SAFETY: `path` is NUL-terminated and `error` is a live slot.
    let voice =
        unsafe { libdengjenLoadVoiceFromConfigPath(FfiStr::from_raw(path.as_ptr()), &mut error) };
    // SAFETY: the message is not read again.
    unsafe { error.manually_release() };
    if voice.is_null() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    if std::env::var_os(CHILD).is_some() {
        return load_invalid_voice();
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.status);
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, b"");
    println!("rule208_log_silent: ok");
    ExitCode::SUCCESS
}
