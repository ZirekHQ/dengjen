use ffi_support::{ExternError, FfiStr};
use libdengjen::libdengjenLoadVoiceFromConfigPath;
use std::ffi::CString;
use std::process::{Command, ExitCode};

const CHILD: &str = "DENGJEN_LOG_SILENT_CHILD";

fn load_invalid_voice() -> ExitCode {
    let dir = std::env::temp_dir().join(format!("dengjen_log_silent_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("voice.onnx.json");
    std::fs::write(&config, "{}").unwrap();
    let path = CString::new(config.to_str().unwrap()).unwrap();
    let mut error = ExternError::success();
    // SAFETY: `path` is NUL-terminated and `error` is a live slot.
    let voice = unsafe { libdengjenLoadVoiceFromConfigPath(FfiStr::from_cstr(&path), &mut error) };
    std::fs::remove_dir_all(&dir).unwrap();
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
    ExitCode::SUCCESS
}
