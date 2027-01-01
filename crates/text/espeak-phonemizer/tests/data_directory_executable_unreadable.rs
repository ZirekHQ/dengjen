#![cfg(any(target_os = "linux", windows))]

use dengjen_espeak_phonemizer::text_to_phonemes;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitStatus};

const DENGJEN_ESPEAKNG_DATA_DIRECTORY: &str = "DENGJEN_ESPEAKNG_DATA_DIRECTORY";
const ESPEAK_DATA_PATH: &str = "ESPEAK_DATA_PATH";
const CHILD: &str = "DENGJEN_TEST_CHILD";

#[cfg(target_os = "linux")]
const REASON: &str = "is not valid UTF-8";
#[cfg(windows)]
const REASON: &str = "has characters outside the system code page";

/// The check runs in a copy of this test program, beside an `espeak-ng-data` folder, that offers
/// real data as a fallback.
#[test]
fn data_beside_an_executable_that_espeak_cannot_read_is_an_error() {
    if std::env::var_os(CHILD).is_some() {
        return assert_the_executable_directory_is_refused();
    }
    let Some(name) = unreadable_name() else {
        println!("skipped: the system code page is not Western");
        return;
    };
    let Some(fallback) = std::env::var_os(DENGJEN_ESPEAKNG_DATA_DIRECTORY) else {
        println!("skipped: {DENGJEN_ESPEAKNG_DATA_DIRECTORY} is not set");
        return;
    };
    let root = std::env::temp_dir().join(format!("dengjen-executable-{}", std::process::id()));

    let status = run_copy_in(&root.join(name), &fallback);

    fs::remove_dir_all(&root).expect("temporary directory removal");
    assert!(status.success(), "the child test failed: {status}");
}

#[cfg(target_os = "linux")]
fn unreadable_name() -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;

    Some(OsString::from_vec(b"Deng\xff".to_vec()))
}

#[cfg(windows)]
fn unreadable_name() -> Option<OsString> {
    const WESTERN_CODE_PAGE: u32 = 1252;
    // SAFETY: `GetACP` takes no arguments and only returns a number.
    let page = unsafe { windows_sys::Win32::Globalization::GetACP() };
    (page == WESTERN_CODE_PAGE).then(|| "Dengē".into())
}

fn run_copy_in(directory: &Path, fallback: &OsString) -> ExitStatus {
    let executable = std::env::current_exe().expect("test executable");
    let copy = directory.join(executable.file_name().expect("file name"));
    fs::create_dir_all(directory.join("espeak-ng-data")).expect("data directory");
    fs::copy(executable, &copy).expect("copy of the test executable");
    child_command(&copy)
        .env(CHILD, "1")
        .env(ESPEAK_DATA_PATH, fallback)
        .env_remove(DENGJEN_ESPEAKNG_DATA_DIRECTORY)
        .status()
        .expect("child test process")
}

/// The Rust test harness stops when an argument, the program name included, is not UTF-8.
#[cfg(target_os = "linux")]
fn child_command(executable: &Path) -> Command {
    use std::os::unix::process::CommandExt;

    let mut command = Command::new(executable);
    command.arg0("child");
    command
}

#[cfg(windows)]
fn child_command(executable: &Path) -> Command {
    Command::new(executable)
}

fn assert_the_executable_directory_is_refused() {
    let executable = std::env::current_exe().expect("test executable");
    let directory = executable.parent().expect("directory").display();

    let message = text_to_phonemes("test", "en-US", None, false, false)
        .expect_err("eSpeak data was loaded from elsewhere")
        .to_string();

    let refusal = format!(
        "Failed to initialize eSpeak-ng: the path `{directory}` {REASON} \
         (the executable's directory)"
    );
    assert!(message.contains(&refusal), "unexpected error: {message}");
}
