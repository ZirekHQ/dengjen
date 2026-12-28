use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);
const STOPPED_MESSAGE: [&str; 4] = [
    "202 OK RECEIVING MESSAGE",
    "200 OK SPEAKING",
    "701 BEGIN",
    "703 STOP",
];

fn binary() -> PathBuf {
    std::env::var_os("SD_DENGJEN_BIN")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_BIN_EXE_sd_dengjen").map(PathBuf::from))
        .expect("set SD_DENGJEN_BIN to the sd_dengjen binary under test")
}

struct Module {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stderr: Receiver<String>,
}

impl Module {
    fn start(voices_dir: &Path) -> Self {
        let mut child = Command::new(binary())
            .env("DENGJEN_VOICES_DIR", voices_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("sd_dengjen must start");
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut errors = child.stderr.take().unwrap();
        let (line_sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                if line_sender.send(line).is_err() {
                    break;
                }
            }
        });
        let (error_sender, stderr) = mpsc::channel();
        thread::spawn(move || {
            let mut text = String::new();
            let _ = errors.read_to_string(&mut text);
            let _ = error_sender.send(text);
        });
        Self {
            stdin: child.stdin.take(),
            child,
            lines,
            stderr,
        }
    }

    fn send(&mut self, script: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        // The module may already have exited, which the assertions then report.
        let _ = stdin.write_all(script.as_bytes());
        let _ = stdin.flush();
    }

    fn expect(&mut self, expected: &[&str]) {
        for line in expected {
            let got = self.lines.recv_timeout(TIMEOUT).expect("a reply in time");
            assert_eq!(&got, line);
        }
    }

    fn finish(mut self) -> (ExitStatus, Vec<String>, String) {
        self.stdin = None;
        let stderr = self.stderr.recv_timeout(TIMEOUT).unwrap_or_else(|_| {
            let _ = self.child.kill();
            panic!("sd_dengjen did not exit");
        });
        let rest = self.lines.iter().collect();
        (self.child.wait().unwrap(), rest, stderr)
    }
}

fn install(voices_dir: &Path, key: &str, config: &str) {
    let dir = voices_dir.join("piper").join(key);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{key}.onnx.json")), config).unwrap();
}

fn hint(dir: &Path) -> String {
    format!(
        "no voices installed in {}; install one with `dengjen voices install ku_TR-berfin_renas-medium`",
        dir.display()
    )
}

#[test]
fn rule198_an_empty_voices_directory_still_initialises_and_refuses_speech() {
    let dir = tempfile::tempdir().unwrap();
    let mut module = Module::start(dir.path());
    module.send("INIT\nLIST VOICES\nSPEAK\nSilav\n.\nQUIT\n");
    module.expect(&[
        &format!("299-dengjen: {}", hint(dir.path())),
        "299 OK LOADED SUCCESSFULLY",
        "304 CANT LIST VOICES",
    ]);
    module.expect(&STOPPED_MESSAGE);
    module.expect(&["210 OK QUIT"]);
    let (status, rest, stderr) = module.finish();
    assert!(status.success());
    assert!(rest.is_empty(), "{rest:?}");
    assert!(stderr.contains(&hint(dir.path())), "{stderr}");
}

#[test]
fn rule198_a_first_line_other_than_init_fails_without_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut module = Module::start(dir.path());
    module.send("QUIT\n");
    let (status, rest, stderr) = module.finish();
    assert!(!status.success());
    assert!(rest.is_empty(), "{rest:?}");
    assert!(
        stderr.contains("server did not start with INIT"),
        "{stderr}"
    );
}

#[test]
fn rule198_end_of_input_exits_successfully() {
    let dir = tempfile::tempdir().unwrap();
    let mut module = Module::start(dir.path());
    module.send("INIT\n");
    let (status, rest, _) = module.finish();
    assert!(status.success());
    assert_eq!(rest.len(), 2);
}

#[test]
fn rule229_voices_are_the_configured_directories_rescanned_per_request() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_TR-b-medium", "{}");
    install(dir.path(), "en_GB-a-low", "{}");
    std::fs::create_dir_all(dir.path().join("piper/de_DE-no-config")).unwrap();
    let mut module = Module::start(dir.path());
    module.send("INIT\nLIST VOICES\n");
    module.expect(&[
        &format!("299-dengjen: 2 voice(s) in {}", dir.path().display()),
        "299 OK LOADED SUCCESSFULLY",
        "200-en_GB-a-low\ten-GB\tnone",
        "200-ku_TR-b-medium\tku-TR\tnone",
        "200 OK VOICE LIST SENT",
    ]);
    install(dir.path(), "fr_FR-c-low", "{}");
    module.send("LIST VOICES fr\n");
    module.expect(&["200-fr_FR-c-low\tfr-FR\tnone", "200 OK VOICE LIST SENT"]);
    assert!(module.finish().0.success());
}

#[test]
fn rule197_an_unloadable_voice_refuses_speech_and_the_session_goes_on() {
    for config in ["{}", "not json"] {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "ku_TR-broken", config);
        let mut module = Module::start(dir.path());
        module.send("INIT\nSPEAK\nSilav\n.\nQUIT\n");
        module.expect(&[
            &format!("299-dengjen: 1 voice(s) in {}", dir.path().display()),
            "299 OK LOADED SUCCESSFULLY",
        ]);
        module.expect(&STOPPED_MESSAGE);
        module.expect(&["210 OK QUIT"]);
        let (status, _, stderr) = module.finish();
        assert!(status.success(), "{config}");
        assert!(stderr.contains("sd_dengjen: "), "{stderr}");
    }
}

#[test]
fn config_text_that_can_forge_log_lines_is_escaped() {
    let dir = tempfile::tempdir().unwrap();
    let config = r#"{"model_type": "a\u001b[2J\nsd_dengjen: forged\u202ec"}"#;
    install(dir.path(), "ku_TR-broken", config);
    let mut module = Module::start(dir.path());
    module.send("INIT\nSPEAK\nSilav\n.\nQUIT\n");

    let (status, _, stderr) = module.finish();

    assert!(status.success());
    assert!(
        stderr.contains(r"`a\u{1b}[2J\nsd_dengjen: forged\u{202e}c`"),
        "{stderr:?}"
    );
    let raw = |c: char| (c.is_control() && c != '\n') || c == '\u{202e}';
    assert!(!stderr.contains(raw), "{stderr:?}");
}

/// The log of a session that speaks one line of more than 1 MiB and then quits.
fn log_of_an_oversized_message(voices_dir: &Path) -> String {
    let mut module = Module::start(voices_dir);
    module.send("INIT\n");
    module.lines.recv_timeout(TIMEOUT).expect("a status line");
    module.expect(&["299 OK LOADED SUCCESSFULLY"]);
    module.send(&format!(
        "SPEAK\n{}\n.\nQUIT\n",
        "x".repeat(1024 * 1024 + 1)
    ));
    module.expect(&STOPPED_MESSAGE);
    module.expect(&["210 OK QUIT"]);
    let (status, _, stderr) = module.finish();
    assert!(status.success());
    stderr
}

#[test]
fn rule229_an_oversized_message_without_voices_logs_the_missing_voices() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        log_of_an_oversized_message(dir.path()),
        format!("sd_dengjen: {}\n", hint(dir.path()))
    );
}

#[test]
fn deviation_sec007_an_oversized_message_with_a_voice_logs_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path(), "ku_TR-x", "{}");
    assert_eq!(
        log_of_an_oversized_message(dir.path()),
        "sd_dengjen: message is over 1048576 bytes\n"
    );
}
