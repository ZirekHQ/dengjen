use std::collections::VecDeque;
use std::io::{self, BufRead, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use dengjen_speechd::{run, Audio, Backend, Chunks, Settings, VoiceInfo};

const MAX_INPUT_BYTES: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);
const READY: &str = "299-ready\n299 OK LOADED SUCCESSFULLY\n";
const RECEIVING: &str = "202 OK RECEIVING MESSAGE\n";
const BEGUN: &str = "202 OK RECEIVING MESSAGE\n200 OK SPEAKING\n701 BEGIN\n";
const END: &str = "702 END\n";
const STOPPED: &str = "703 STOP\n";
const PAUSED: &str = "704 PAUSE\n";
const BYE: &str = "210 OK QUIT\n";

#[derive(Default)]
struct Progress {
    released: usize,
    drained: usize,
}

#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<Progress>, Condvar)>);

impl Gate {
    fn wait_drained(&self, parts: usize) {
        let (lock, signal) = &*self.0;
        let guard = lock.lock().unwrap();
        let (_guard, timeout) = signal
            .wait_timeout_while(guard, TIMEOUT, |p| p.drained < parts)
            .unwrap();
        assert!(!timeout.timed_out(), "input was not read in time");
    }

    fn release(&self) {
        let next = {
            let mut progress = self.0 .0.lock().unwrap();
            progress.released += 1;
            progress.released + 1
        };
        self.0 .1.notify_all();
        self.wait_drained(next);
    }
}

/// Hands out the next part only once the gate releases it.
struct Staged {
    parts: VecDeque<Vec<u8>>,
    buffer: Vec<u8>,
    position: usize,
    taken: usize,
    gate: Gate,
}

impl Read for Staged {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = self.fill_buf()?.read(out)?;
        self.consume(count);
        Ok(count)
    }
}

impl BufRead for Staged {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.position == self.buffer.len() {
            let (lock, signal) = &*self.gate.0;
            let mut progress = lock.lock().unwrap();
            progress.drained = self.taken;
            signal.notify_all();
            if let Some(part) = self.parts.pop_front() {
                let taken = self.taken;
                let _wait = signal
                    .wait_timeout_while(progress, TIMEOUT, |p| p.released < taken)
                    .unwrap();
                self.buffer = part;
                self.position = 0;
                self.taken += 1;
            }
        }
        Ok(&self.buffer[self.position..])
    }

    fn consume(&mut self, amount: usize) {
        self.position += amount;
    }
}

type Plan = Result<Vec<Result<Audio, String>>, String>;
type Calls = Arc<Mutex<Vec<(String, Settings)>>>;

struct Fake {
    init: Result<String, String>,
    voices: Vec<VoiceInfo>,
    plans: VecDeque<Plan>,
    release_at_chunk: Option<usize>,
    gate: Gate,
    calls: Calls,
}

fn voice(name: &str, language: &str, variant: &str) -> VoiceInfo {
    VoiceInfo {
        name: name.to_owned(),
        language: language.to_owned(),
        variant: variant.to_owned(),
    }
}

fn audio(samples: &[i16]) -> Result<Audio, String> {
    Ok(Audio {
        sample_rate: 22050,
        samples: samples.to_vec(),
    })
}

fn boom() -> Result<Audio, String> {
    Err("boom".to_owned())
}

fn ramp(count: i16) -> Vec<i16> {
    (0..count).collect()
}

impl Fake {
    fn new() -> Self {
        Self {
            init: Ok("ready".to_owned()),
            voices: vec![
                voice("ku_TR-x", "ku-TR", "none"),
                voice("en_GB-y", "en-GB", "female1"),
            ],
            plans: VecDeque::new(),
            release_at_chunk: None,
            gate: Gate::default(),
            calls: Calls::default(),
        }
    }

    fn with_plans(plans: impl IntoIterator<Item = Plan>) -> Self {
        Self {
            plans: plans.into_iter().collect(),
            ..Self::new()
        }
    }
}

impl Backend for Fake {
    fn init(&mut self) -> Result<String, String> {
        self.init.clone()
    }

    fn voices(&self) -> Vec<VoiceInfo> {
        self.voices.clone()
    }

    fn synthesize<'a>(&'a mut self, text: &str, settings: &Settings) -> Result<Chunks<'a>, String> {
        self.gate.wait_drained(1);
        self.calls
            .lock()
            .unwrap()
            .push((text.to_owned(), settings.clone()));
        let plan = self
            .plans
            .pop_front()
            .unwrap_or_else(|| Ok(vec![audio(&[1, 2])]));
        let release_at = self.release_at_chunk;
        let gate = self.gate.clone();
        Ok(Box::new(plan?.into_iter().enumerate().map(
            move |(index, chunk)| {
                if release_at == Some(index) {
                    gate.release();
                }
                chunk
            },
        )))
    }
}

/// Releases the next input part as soon as the output ends with `trigger`.
struct Tap {
    bytes: Vec<u8>,
    trigger: Option<&'static str>,
    gate: Gate,
}

impl Write for Tap {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(data);
        if self
            .trigger
            .is_some_and(|t| self.bytes.ends_with(t.as_bytes()))
        {
            self.trigger = None;
            self.gate.release();
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Ran {
    result: io::Result<()>,
    output: Vec<u8>,
    calls: Vec<(String, Settings)>,
}

impl Ran {
    fn texts(&self) -> Vec<&str> {
        self.calls.iter().map(|(text, _)| text.as_str()).collect()
    }

    #[track_caller]
    fn expect(&self, parts: &[&[u8]]) {
        assert!(self.result.is_ok(), "{:?}", self.result);
        let expected = parts.concat();
        assert!(
            self.output == expected,
            "got:\n{}\nwant:\n{}",
            preview(&self.output),
            preview(&expected)
        );
    }
}

fn preview(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(2000)]).into_owned()
}

fn drive(fake: Fake, parts: &[&[u8]], trigger: Option<&'static str>) -> Ran {
    let calls = fake.calls.clone();
    let gate = fake.gate.clone();
    let input = Staged {
        parts: parts.iter().map(|part| part.to_vec()).collect(),
        buffer: Vec::new(),
        position: 0,
        taken: 0,
        gate: gate.clone(),
    };
    let mut tap = Tap {
        bytes: Vec::new(),
        trigger,
        gate,
    };
    let result = run(fake, input, &mut tap);
    let calls = calls.lock().unwrap().clone();
    Ran {
        result,
        output: tap.bytes,
        calls,
    }
}

/// Runs `INIT` followed by `script`.
fn session_with(fake: Fake, script: impl AsRef<[u8]>) -> Ran {
    let input = [b"INIT\n".as_slice(), script.as_ref()].concat();
    drive(fake, &[&input], None)
}

fn session(script: impl AsRef<[u8]>) -> Ran {
    session_with(Fake::new(), script)
}

#[track_caller]
fn replies(script: impl AsRef<[u8]>, expected: &str) {
    session(script).expect(&[READY.as_bytes(), expected.as_bytes()]);
}

fn speak(text: &str) -> String {
    format!("SPEAK\n{text}\n.\n")
}

fn ssml(body: &str) -> String {
    speak(&format!("<speak>{body}</speak>"))
}

fn mark(name: &str) -> String {
    format!("<mark name=\"{name}\"/>")
}

fn reached(name: &str) -> Vec<u8> {
    format!("700-{name}\n700 INDEX MARK\n").into_bytes()
}

fn frame_at(samples: &[i16], rate: u32) -> Vec<u8> {
    let mut out = format!(
        "705-bits=16\n705-num_channels=1\n705-sample_rate={rate}\n705-num_samples={}\n705-big_endian=0\n705-AUDIO\0",
        samples.len()
    )
    .into_bytes();
    for byte in samples.iter().flat_map(|s| s.to_le_bytes()) {
        match byte {
            b'\n' | 0x7d => out.extend([0x7d, byte ^ 0x20]),
            _ => out.push(byte),
        }
    }
    out.extend_from_slice(b"\n705 AUDIO\n");
    out
}

fn frame(samples: &[i16]) -> Vec<u8> {
    frame_at(samples, 22050)
}

fn default_message() -> Vec<u8> {
    [BEGUN.as_bytes(), &frame(&[1, 2]), END.as_bytes()].concat()
}

#[test]
fn rule198_init_reports_the_backend_message() {
    replies("", "");
}

#[test]
fn rule198_a_failed_init_replies_399_and_reads_no_further() {
    let mut fake = Fake::new();
    fake.init = Err("no runtime".to_owned());
    session_with(fake, "QUIT\n").expect(&[b"399-no runtime\n399 ERR CANT INIT MODULE\n"]);
}

#[test]
fn rule198_a_first_line_other_than_init_is_an_error_without_a_reply() {
    let long = "x".repeat(MAX_INPUT_BYTES + 1);
    for input in ["", "QUIT\n", "init\n", "INIT \n", "\nINIT\n", long.as_str()] {
        let ran = drive(Fake::new(), &[input.as_bytes()], None);
        let error = ran.result.expect_err("must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "server did not start with INIT");
        assert!(ran.output.is_empty());
    }
}

#[test]
fn rule198_init_accepts_a_crlf_line_ending() {
    drive(Fake::new(), &[b"INIT\r\nQUIT\r\n"], None).expect(&[READY.as_bytes(), BYE.as_bytes()]);
}

#[test]
fn rule198_a_read_error_ends_the_session_with_that_error() {
    struct Broken(&'static [u8]);
    impl Read for Broken {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "gone"));
            }
            self.0.read(out)
        }
    }
    let mut output = Vec::new();
    let result = run(
        Fake::new(),
        io::BufReader::new(Broken(b"INIT\n")),
        &mut output,
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    assert_eq!(output, READY.as_bytes());
}

#[test]
fn rule198_quit_replies_and_ignores_what_follows() {
    replies("QUIT\nBOGUS\n", BYE);
}

#[test]
fn rule198_stop_and_pause_are_silent_when_idle() {
    replies("STOP\nPAUSE\nQUIT\n", BYE);
}

#[test]
fn rule198_unknown_and_wrongly_cased_lines_reply_300() {
    for line in [
        "INIT",
        "",
        "NOPE",
        "speak",
        "Quit",
        "STOP ",
        " SPEAK",
        "LIST",
        "LIST  VOICES",
        "list voices",
        "SET x",
        "debug ON f",
    ] {
        replies(format!("{line}\n"), "300 ERR UNKNOWN COMMAND\n");
    }
}

#[test]
fn rule198_debug_replies_depend_on_its_words() {
    for (line, reply) in [
        ("DEBUG ON /tmp/x", "200 OK DEBUGGING ON\n"),
        ("DEBUGX ON f", "200 OK DEBUGGING ON\n"),
        ("DEBUG OFF", "200 OK DEBUGGING OFF\n"),
        ("DEBUG OFF extra", "200 OK DEBUGGING OFF\n"),
        ("DEBUG", "302 ERROR BAD SYNTAX\n"),
        ("DEBUG ON", "302 ERROR BAD SYNTAX\n"),
        ("DEBUG on f", "302 ERROR BAD SYNTAX\n"),
    ] {
        replies(format!("{line}\n"), reply);
    }
}

const KU_ROW: &str = "200-ku_TR-x\tku-TR\tnone\n";
const EN_ROW: &str = "200-en_GB-y\ten-GB\tfemale1\n";
const SENT: &str = "200 OK VOICE LIST SENT\n";
const NO_LIST: &str = "304 CANT LIST VOICES\n";

#[test]
fn rule230_list_voices_filters_by_language_and_variant() {
    let both = format!("{KU_ROW}{EN_ROW}{SENT}");
    let ku = format!("{KU_ROW}{SENT}");
    let en = format!("{EN_ROW}{SENT}");
    for (line, expected) in [
        ("LIST VOICES", both.as_str()),
        ("LIST VOICESxyz", both.as_str()),
        ("LIST VOICES ku", ku.as_str()),
        ("LIST VOICES KU", ku.as_str()),
        ("LIST VOICES ku-tr", ku.as_str()),
        ("LIST VOICES ku NONE", ku.as_str()),
        ("LIST VOICES en female1 extra", en.as_str()),
        ("LIST VOICES ku female1", NO_LIST),
        ("LIST VOICES k", NO_LIST),
        ("LIST VOICES ku-IQ", NO_LIST),
        ("LIST VOICES NULL", NO_LIST),
    ] {
        replies(format!("{line}\n"), expected);
    }
}

#[test]
fn rule198_list_voices_without_voices_replies_304() {
    let mut fake = Fake::new();
    fake.voices.clear();
    session_with(fake, "LIST VOICES\n").expect(&[READY.as_bytes(), NO_LIST.as_bytes()]);
}

#[test]
fn deviation_rule230_list_voices_reads_underscore_as_hyphen() {
    replies("LIST VOICES ku_TR\n", &format!("{KU_ROW}{SENT}"));
}

#[test]
fn rule198_each_block_command_has_its_own_replies() {
    for (script, expected) in [
        (
            "SET\n.\n",
            "203 OK RECEIVING SETTINGS\n203 OK SETTINGS RECEIVED\n",
        ),
        (
            "AUDIO\naudio_output_method=server\n.\n",
            "207 OK RECEIVING AUDIO SETTINGS\n203 OK AUDIO INITIALIZED\n",
        ),
        (
            "AUDIO\naudio_output_method=alsa\n.\n",
            "207 OK RECEIVING AUDIO SETTINGS\n303 ERROR INVALID PARAMETER OR VALUE\n",
        ),
        (
            "AUDIO\nnonsense\n.\n",
            "207 OK RECEIVING AUDIO SETTINGS\n302 ERROR BAD SYNTAX\n",
        ),
        (
            "LOGLEVEL\nlog_level=-3\n.\n",
            "207 OK RECEIVING LOGLEVEL SETTINGS\n203 OK LOGLEVEL SET\n",
        ),
        (
            "LOGLEVEL\nlog_level=high\n.\n",
            "207 OK RECEIVING LOGLEVEL SETTINGS\n303 ERROR INVALID PARAMETER OR VALUE\n",
        ),
    ] {
        replies(script, expected);
    }
}

#[test]
fn rule198_end_of_input_inside_a_block_ends_silently() {
    for (script, expected) in [
        ("SPEAK\nhello\n", RECEIVING),
        ("CHAR\n", RECEIVING),
        ("SET\nrate=1\n", "203 OK RECEIVING SETTINGS\n"),
        ("AUDIO\n", "207 OK RECEIVING AUDIO SETTINGS\n"),
        ("LOGLEVEL\n", "207 OK RECEIVING LOGLEVEL SETTINGS\n"),
    ] {
        replies(script, expected);
    }
}

#[test]
fn rule198_blocks_drop_crlf_and_one_leading_dot() {
    let ran = session("SPEAK\r\n..a\r\n...\r\n.b.\r\n.\r\n");
    ran.expect(&[READY.as_bytes(), &default_message()]);
    assert_eq!(ran.texts(), [".a\n..\nb."]);
}

#[test]
fn rule198_invalid_utf8_is_replaced() {
    let ran = session(b"SPEAK\na\xffb\n.\n");
    assert_eq!(ran.texts(), ["a\u{fffd}b"]);
}

fn set(lines: &str) -> String {
    format!("SET\n{lines}.\n")
}

fn settings_reply(result: &str) -> String {
    format!("203 OK RECEIVING SETTINGS\n{result}\n")
}

fn settings_after(script: &str) -> Settings {
    let ran = session(format!("{script}{}", speak("x")));
    ran.calls.last().expect("spoken").1.clone()
}

#[test]
fn rule049_set_values_reach_the_backend_and_persist() {
    let script = set("rate=-100\npitch=100\nvolume=+5\nlanguage=a=b\nsynthesis_voice=ku_TR-x\n");
    let ran = session(format!("{script}{}{}", speak("one"), speak("two")));
    let expected = Settings {
        rate: -100,
        pitch: 100,
        volume: 5,
        language: Some("a=b".to_owned()),
        synthesis_voice: Some("ku_TR-x".to_owned()),
    };
    assert_eq!(
        ran.calls,
        [
            ("one".to_owned(), expected.clone()),
            ("two".to_owned(), expected)
        ]
    );
}

#[test]
fn rule198_null_clears_language_and_voice() {
    let script =
        set("language=ku\nsynthesis_voice=v\n") + &set("language=NULL\nsynthesis_voice=NULL\n");
    assert_eq!(settings_after(&script), Settings::default());
}

#[test]
fn rule198_ignored_names_are_accepted_without_effect() {
    let lines = "punctuation_mode=all\nspelling_mode=on\ncap_let_recogn=icon\nvoice=MALE1\npitch_range=-100\n";
    replies(set(lines), &settings_reply("203 OK SETTINGS RECEIVED"));
    assert_eq!(settings_after(&set(lines)), Settings::default());
}

#[test]
fn rule198_bad_lines_reply_302_or_303_and_change_nothing() {
    for (line, code) in [
        ("rate", "302 ERROR BAD SYNTAX"),
        ("rate=", "302 ERROR BAD SYNTAX"),
        ("=5", "302 ERROR BAD SYNTAX"),
        ("", "302 ERROR BAD SYNTAX"),
        ("rate=101", "303 ERROR INVALID PARAMETER OR VALUE"),
        ("pitch=-101", "303 ERROR INVALID PARAMETER OR VALUE"),
        ("volume= 5", "303 ERROR INVALID PARAMETER OR VALUE"),
        ("rate=fast", "303 ERROR INVALID PARAMETER OR VALUE"),
        ("pitch_range=101", "303 ERROR INVALID PARAMETER OR VALUE"),
        ("RATE=5", "303 ERROR INVALID PARAMETER OR VALUE"),
        ("bogus=1", "303 ERROR INVALID PARAMETER OR VALUE"),
    ] {
        let script = set(&format!("{line}\n"));
        replies(&script, &settings_reply(code));
        assert_eq!(settings_after(&script), Settings::default(), "{line:?}");
    }
}

#[test]
fn rule198_the_last_bad_line_decides_and_valid_lines_still_apply() {
    let syntax_last = set("bogus=1\nrate=7\nnonsense\npitch=8\n");
    replies(&syntax_last, &settings_reply("302 ERROR BAD SYNTAX"));
    let param_last = set("nonsense\nbogus=1\n");
    replies(
        &param_last,
        &settings_reply("303 ERROR INVALID PARAMETER OR VALUE"),
    );
    let settings = settings_after(&syntax_last);
    assert_eq!((settings.rate, settings.pitch), (7, 8));
}

#[test]
fn rule049_engine_levels_follow_the_speechd_scales() {
    let with = |rate, pitch, volume| Settings {
        rate,
        pitch,
        volume,
        ..Settings::default()
    };
    for (value, rate, pitch, volume) in [
        (0, None, None, None),
        (1, Some(10), Some(51), None),
        (2, Some(11), Some(51), None),
        (-1, Some(10), Some(50), Some(99)),
        (-5, Some(10), Some(48), Some(95)),
        (50, Some(30), Some(75), None),
        (-50, Some(5), Some(25), Some(50)),
        (100, Some(50), Some(100), None),
        (-100, Some(0), Some(0), Some(0)),
        (101, Some(50), Some(100), None),
        (1000, Some(100), Some(100), None),
        (-1000, Some(0), Some(0), Some(0)),
    ] {
        let settings = with(value, value, value);
        assert_eq!(
            (
                settings.engine_rate(),
                settings.engine_pitch(),
                settings.engine_volume()
            ),
            (rate, pitch, volume),
            "{value}"
        );
    }
}

#[test]
fn rule197_a_spoken_message_begins_sends_audio_and_ends() {
    let ran = session("SPEAK\nSilav\n.\n");
    ran.expect(&[READY.as_bytes(), &default_message()]);
    assert_eq!(ran.texts(), ["Silav"]);
}

#[test]
fn rule197_audio_frame_bytes_are_exact_and_escaped() {
    let fake = Fake::with_plans([Ok(vec![audio(&[0x0201, -2, 0x7d0a]), audio(&[])])]);
    session_with(fake, speak("x")).expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        b"705-bits=16\n705-num_channels=1\n705-sample_rate=22050\n705-num_samples=3\n705-big_endian=0\n705-AUDIO\0\x01\x02\xfe\xff\x7d\x2a\x7d\x5d\n705 AUDIO\n",
        b"705-bits=16\n705-num_channels=1\n705-sample_rate=22050\n705-num_samples=0\n705-big_endian=0\n705-AUDIO\0\n705 AUDIO\n",
        END.as_bytes(),
    ]);
}

#[test]
fn rule197_no_chunks_still_begins_and_ends() {
    session_with(Fake::with_plans([Ok(Vec::new())]), speak("x")).expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        END.as_bytes(),
    ]);
}

#[test]
fn rule197_refused_synthesis_is_begun_and_stopped() {
    let fake = Fake::with_plans([Err("no voice".to_owned())]);
    session_with(fake, speak("a") + &speak("b")).expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        STOPPED.as_bytes(),
        &default_message(),
    ]);
}

#[test]
fn rule197_a_refused_later_utterance_stops_the_message() {
    let fake = Fake::with_plans([Ok(vec![audio(&[3])]), Err("no".to_owned())]);
    let body = format!("a.{}b.{}c", mark("m"), mark("n"));
    let ran = session_with(fake, ssml(&body));
    ran.expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&[3]),
        &reached("m"),
        STOPPED.as_bytes(),
    ]);
    assert_eq!(ran.texts(), ["a.", "b."]);
}

#[test]
fn rule197_messages_without_text_reply_301() {
    let marks_only = format!("<speak>{}</speak>", mark("a"));
    for text in [
        "",
        "<speak></speak>",
        "<speak> <break/> </speak>",
        &marks_only,
    ] {
        let ran = session(speak(text));
        ran.expect(&[
            READY.as_bytes(),
            RECEIVING.as_bytes(),
            b"301 ERROR CANT SPEAK\n",
        ]);
        assert!(ran.calls.is_empty(), "{text:?}");
    }
    for command in ["SPEAK", "CHAR", "KEY", "SOUND_ICON"] {
        replies(
            format!("{command}\n.\n"),
            "202 OK RECEIVING MESSAGE\n301 ERROR CANT SPEAK\n",
        );
    }
}

#[test]
fn rule197_multi_line_char_key_and_icon_reply_305() {
    for command in ["CHAR", "KEY", "SOUND_ICON"] {
        replies(
            format!("{command}\na\nb\n.\n"),
            "202 OK RECEIVING MESSAGE\n305 DATA MORE THAN ONE LINE\n",
        );
    }
}

#[test]
fn rule197_space_is_spelled_out_only_for_char_and_key() {
    for (command, sent, spoken) in [
        ("CHAR", "space", " "),
        ("KEY", "space", " "),
        ("SOUND_ICON", "space", "space"),
        ("CHAR", "Space", "Space"),
        ("CHAR", "<speak>a</speak>", "<speak>a</speak>"),
        ("SPEAK", "space", "space"),
    ] {
        let ran = session(format!("{command}\n{sent}\n.\n"));
        ran.expect(&[READY.as_bytes(), &default_message()]);
        assert_eq!(ran.texts(), [spoken], "{command} {sent}");
    }
}

#[test]
fn deviation_rule197_a_failure_after_audio_stops_the_message() {
    let fake = Fake::with_plans([Ok(vec![audio(&[3]), boom(), audio(&[4])])]);
    let body = format!("a.{}b", mark("m"));
    let ran = session_with(fake, ssml(&body) + "BOGUS\n");
    ran.expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&[3]),
        STOPPED.as_bytes(),
        b"300 ERR UNKNOWN COMMAND\n",
    ]);
    assert_eq!(ran.texts(), ["a."]);
}

#[test]
fn deviation_rule197_a_failure_with_inner_marks_plays_what_arrived_and_stops() {
    let fake = Fake::with_plans([Ok(vec![audio(&[3, 4]), boom()])]);
    let body = format!("ab{}cd.{}{}e", mark("m"), mark("end"), mark("n"));
    let ran = session_with(fake, ssml(&body));
    ran.expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&[3, 4]),
        STOPPED.as_bytes(),
    ]);
    assert_eq!(ran.calls.len(), 1);
}

#[test]
fn deviation_rule197_a_failing_later_utterance_stops_the_message() {
    let fake = Fake::with_plans([Ok(vec![audio(&[3])]), Ok(vec![boom()])]);
    let body = format!("a.{}b", mark("m"));
    session_with(fake, ssml(&body)).expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&[3]),
        &reached("m"),
        STOPPED.as_bytes(),
    ]);
}

#[test]
fn deviation_rule197_a_failure_before_any_audio_stops_the_message() {
    let fake = Fake::with_plans([Ok(vec![boom()])]);
    session_with(fake, speak("x") + "BOGUS\n").expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        STOPPED.as_bytes(),
        b"300 ERR UNKNOWN COMMAND\n",
    ]);
}

#[track_caller]
fn marked(body: &str, chunks: Vec<Result<Audio, String>>, expected: &[&[u8]]) {
    let ran = session_with(Fake::with_plans([Ok(chunks)]), ssml(body));
    let head = [READY.as_bytes(), BEGUN.as_bytes()].concat();
    let parts = [&[head.as_slice()], expected, &[END.as_bytes()]].concat();
    ran.expect(&parts);
}

#[test]
fn rule048_mark_lands_at_its_share_of_the_samples() {
    let samples: Vec<i16> = (0..44100u32).map(|i| (i % 30000) as i16).collect();
    let body = format!("abcdefghij{}klmnopqrstuvwxyzabcdefghijklmn", mark("m"));
    marked(
        &body,
        vec![audio(&samples[..20000]), audio(&samples[20000..])],
        &[
            &frame(&samples[..11025]),
            &reached("m"),
            &frame(&samples[11025..]),
        ],
    );
}

#[test]
fn rule048_offsets_count_characters_and_round_down() {
    let samples = ramp(10);
    marked(
        &format!("ê{}ûî", mark("m")),
        vec![audio(&samples)],
        &[&frame(&samples[..3]), &reached("m"), &frame(&samples[3..])],
    );
}

#[test]
fn rule048_marks_at_one_place_follow_each_other() {
    let samples = ramp(100);
    marked(
        &format!("ab{}{}cd", mark("a"), mark("b")),
        vec![audio(&samples)],
        &[
            &frame(&samples[..50]),
            &reached("a"),
            &reached("b"),
            &frame(&samples[50..]),
        ],
    );
}

#[test]
fn rule048_a_mark_at_the_end_follows_the_audio() {
    let samples = ramp(100);
    marked(
        &format!("ab{}cd{}", mark("m"), mark("e")),
        vec![audio(&samples)],
        &[
            &frame(&samples[..50]),
            &reached("m"),
            &frame(&samples[50..]),
            &reached("e"),
        ],
    );
}

#[test]
fn rule048_only_end_marks_leave_the_audio_streamed_by_chunk() {
    marked(
        &format!("abcd{}", mark("e")),
        vec![audio(&[1]), audio(&[2])],
        &[&frame(&[1]), &frame(&[2]), &reached("e")],
    );
}

#[test]
fn rule048_a_mark_before_the_text_precedes_the_audio() {
    marked(
        &format!("{}abcd", mark("s")),
        vec![audio(&[1]), audio(&[2])],
        &[&reached("s"), &frame(&[1, 2])],
    );
}

#[test]
fn rule048_placed_marks_send_no_frame_for_empty_audio() {
    marked(
        &format!("ab{}cd", mark("m")),
        vec![audio(&[])],
        &[&reached("m")],
    );
}

#[test]
fn rule048_placed_audio_uses_the_last_chunk_sample_rate() {
    let slow = Ok(Audio {
        sample_rate: 16000,
        samples: vec![1],
    });
    marked(
        &format!("a{}b", mark("m")),
        vec![slow, audio(&[2])],
        &[&frame(&[1]), &reached("m"), &frame(&[2])],
    );
}

#[test]
fn rule081_offsets_are_measured_in_the_trimmed_text() {
    let samples = ramp(100);
    for (body, at) in [
        (format!("  ab{}cd  ", mark("m")), 50),
        (format!("ab {}cd", mark("m")), 40),
    ] {
        marked(
            &body,
            vec![audio(&samples)],
            &[
                &frame(&samples[..at]),
                &reached("m"),
                &frame(&samples[at..]),
            ],
        );
    }
}

#[track_caller]
fn groups(body: &str, expected: &[&str]) {
    let ran = session(ssml(body));
    assert!(ran.result.is_ok());
    assert_eq!(ran.texts(), expected, "{body}");
}

#[test]
fn rule081_every_sentence_end_starts_a_new_utterance() {
    for end in ['.', '!', '?', '…', ':', ';'] {
        let first = format!("a{end}");
        groups(&format!("{first} {}b", mark("m")), &[&first, "b"]);
    }
    groups(&format!("a,{}b", mark("m")), &["a,b"]);
}

#[test]
fn rule081_one_piece_of_text_is_not_split_and_blank_text_starts_nothing() {
    groups("a. b. c", &["a. b. c"]);
    groups(&format!("a.{} {}", mark("m"), mark("n")), &["a."]);
}

#[test]
fn rule081_an_utterance_is_cut_at_400_characters() {
    let under = "a".repeat(399);
    let full = "a".repeat(400);
    let joined = format!("{under}b");
    groups(&format!("{under}{}b", mark("m")), &[&joined]);
    groups(&format!("{full}{}b", mark("m")), &[&full, "b"]);
}

#[test]
fn rule081_a_blank_full_group_sends_only_its_marks() {
    let body = format!("{}{}x", " ".repeat(400), mark("a"));
    let ran = session(ssml(&body));
    ran.expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &reached("a"),
        &frame(&[1, 2]),
        END.as_bytes(),
    ]);
    assert_eq!(ran.texts(), ["x"]);
}

#[test]
fn rule081_plain_text_is_sent_untouched() {
    for text in [" a. b ", "a < b &amp; c > d", "<SPEAK>a</SPEAK>", "   "] {
        let ran = session(speak(text));
        assert_eq!(ran.texts(), [text]);
    }
    assert_eq!(session(speak("  <speak>a</speak>")).texts(), ["a"]);
}

#[test]
fn rule081_entities_decode_once_and_unknown_ones_stay() {
    groups(
        "&lt;&gt;&amp;&quot;&apos;&#233;&#xE9;&#X41;",
        &["<>&\"'ééA"],
    );
    groups(
        "&amp;lt; &bogus; &#xD800; &#zz; &x",
        &["&lt; &bogus; &#xD800; &#zz; &x"],
    );
}

#[test]
fn rule081_tags_are_removed_and_only_some_keep_words_apart() {
    groups("co<emphasis>ld</emphasis>", &["cold"]);
    groups("<s>One</s><s>Two</s>", &["One  Two"]);
    groups("<p>One</p>Two<break/>Three", &["One Two Three"]);
    groups(r#"<sub alias="a > b">word</sub><x y='>'/>!"#, &["word!"]);
    groups("a<b", &["a"]);
}

#[test]
fn rule151_quoted_mark_names_are_reported() {
    for (tag, name) in [
        (r#"<mark name="__spd_0"/>"#, "__spd_0"),
        ("<mark name='0:4'/>", "0:4"),
        (r#"<mark id="1" name="a b"/>"#, "a b"),
        (r#"<mark xname="q"/>"#, "q"),
    ] {
        marked(
            &format!("ab{tag}"),
            vec![audio(&[1])],
            &[&frame(&[1]), &reached(name)],
        );
    }
}

#[test]
fn rule151_unsafe_or_malformed_marks_are_dropped() {
    for tag in [
        "<mark/>",
        "<mark name=\"\"/>",
        "<mark name=x/>",
        "<marker name=\"m\"/>",
        "<mark name=\"a\nb\"/>",
        "<mark name=\"a\rb\"/>",
        "<mark name=\"a\tb\"/>",
        "<mark name=\"a\u{1}b\"/>",
    ] {
        let ran = session(ssml(&format!("a.{tag}b")));
        ran.expect(&[READY.as_bytes(), &default_message()]);
        assert_eq!(ran.texts(), ["a.b"], "{tag:?}");
    }
}

#[test]
fn rule196_an_interrupt_queued_during_speech_stops_it() {
    for (queued, ending) in [
        ("STOP\n", STOPPED.to_owned()),
        ("PAUSE\n", PAUSED.to_owned()),
        ("QUIT\n", format!("{STOPPED}{BYE}")),
        ("STOP\nPAUSE\n", STOPPED.to_owned()),
        ("PAUSE\nSTOP\n", PAUSED.to_owned()),
        ("QUIT\nSTOP\n", format!("{STOPPED}{BYE}")),
    ] {
        session(speak("x") + queued).expect(&[
            READY.as_bytes(),
            BEGUN.as_bytes(),
            ending.as_bytes(),
        ]);
    }
}

#[test]
fn rule196_other_queued_commands_are_answered_after_the_speech() {
    session(speak("x") + "BOGUS\n").expect(&[
        READY.as_bytes(),
        &default_message(),
        b"300 ERR UNKNOWN COMMAND\n",
    ]);
}

#[test]
fn rule196_command_words_inside_a_block_do_not_interrupt() {
    for command in ["SPEAK", "CHAR", "KEY", "SOUND_ICON"] {
        let ran = session(speak("x") + &format!("{command}\nSTOP\n.\n"));
        ran.expect(&[READY.as_bytes(), &default_message(), &default_message()]);
        assert_eq!(ran.texts(), ["x", "STOP"]);
    }
    for command in ["SET", "AUDIO", "LOGLEVEL"] {
        let ran = session(speak("x") + &format!("{command}\nQUIT\n.\n"));
        let head = [READY.as_bytes(), &default_message()].concat();
        assert!(ran.output.starts_with(&head), "{command}");
        assert!(ran.output.ends_with(b"302 ERROR BAD SYNTAX\n"), "{command}");
    }
}

#[test]
fn rule196_an_interrupt_behind_another_message_stops_the_current_one() {
    let ran = session(speak("a") + &speak("b") + "STOP\n");
    ran.expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        STOPPED.as_bytes(),
        &default_message(),
    ]);
    assert_eq!(ran.texts(), ["a", "b"]);
}

#[test]
fn rule196_a_stop_between_chunks_keeps_the_audio_already_sent() {
    let mut fake = Fake::with_plans([Ok(vec![audio(&[3]), audio(&[4])])]);
    fake.release_at_chunk = Some(1);
    let first = format!("INIT\n{}", speak("x"));
    drive(fake, &[first.as_bytes(), b"STOP\n"], None).expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&[3]),
        STOPPED.as_bytes(),
    ]);
}

#[test]
fn rule196_a_stop_between_marks_sends_no_further_mark() {
    let samples = ramp(100);
    let body = format!("a{}b{}cd", mark("a"), mark("b"));
    let first = format!("INIT\n{}", ssml(&body));
    let fake = Fake::with_plans([Ok(vec![audio(&samples)])]);
    drive(
        fake,
        &[first.as_bytes(), b"STOP\n"],
        Some("700-a\n700 INDEX MARK\n"),
    )
    .expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&samples[..25]),
        &reached("a"),
        &frame(&samples[25..50]),
        STOPPED.as_bytes(),
    ]);
}

#[test]
fn rule196_a_pause_before_an_end_mark_suppresses_it() {
    let body = format!("ab{}", mark("e"));
    let first = format!("INIT\n{}", ssml(&body));
    let fake = Fake::with_plans([Ok(vec![audio(&[1])])]);
    let audio_end = "\n705 AUDIO\n";
    drive(fake, &[first.as_bytes(), b"PAUSE\n"], Some(audio_end)).expect(&[
        READY.as_bytes(),
        BEGUN.as_bytes(),
        &frame(&[1]),
        PAUSED.as_bytes(),
    ]);
}

fn fill(length: usize) -> String {
    "a".repeat(length)
}

#[test]
fn input_of_exactly_the_limit_is_accepted() {
    let half = MAX_INPUT_BYTES / 2;
    for (block, spoken) in [
        (fill(MAX_INPUT_BYTES), fill(MAX_INPUT_BYTES)),
        (fill(MAX_INPUT_BYTES - 1) + "\r", fill(MAX_INPUT_BYTES - 1)),
        (
            format!("{}\n{}", fill(half), fill(half - 1)),
            format!("{}\n{}", fill(half), fill(half - 1)),
        ),
        (
            format!("..{}", fill(MAX_INPUT_BYTES - 2)),
            format!(".{}", fill(MAX_INPUT_BYTES - 2)),
        ),
    ] {
        let ran = session(speak(&block));
        ran.expect(&[READY.as_bytes(), &default_message()]);
        assert!(ran.texts() == [spoken.as_str()], "text differs");
    }
}

#[test]
fn a_settings_block_of_exactly_the_limit_is_applied() {
    let value = fill(MAX_INPUT_BYTES - "language=".len());
    let settings = settings_after(&set(&format!("language={value}\n")));
    assert!(settings.language == Some(value), "language differs");
}

fn oversized_blocks() -> Vec<String> {
    let half = MAX_INPUT_BYTES / 2;
    vec![
        fill(MAX_INPUT_BYTES + 1),
        fill(MAX_INPUT_BYTES) + "\r",
        format!("{}\n{}", fill(half), fill(half)),
        format!("..{}", fill(MAX_INPUT_BYTES - 1)),
        format!("{}b", "a\n".repeat(half + 1)),
        format!("{}\nSTOP\nQUIT", fill(MAX_INPUT_BYTES + 1)),
    ]
}

#[test]
fn deviation_sec007_an_oversized_message_is_reported_stopped() {
    for command in ["SPEAK", "CHAR", "KEY", "SOUND_ICON"] {
        for block in oversized_blocks() {
            let ran = session(format!("{command}\n{block}\n.\n{}", speak("x")));
            ran.expect(&[
                READY.as_bytes(),
                BEGUN.as_bytes(),
                STOPPED.as_bytes(),
                &default_message(),
            ]);
            assert_eq!(ran.texts(), ["x"]);
        }
    }
}

#[test]
fn deviation_sec007_an_oversized_settings_block_applies_nothing() {
    let many = format!("{}rate=5", "rate=5\n".repeat(MAX_INPUT_BYTES / 7 + 1));
    let huge = format!("rate=5\nlanguage={}", fill(MAX_INPUT_BYTES));
    for (command, opening) in [
        ("SET", "203 OK RECEIVING SETTINGS\n"),
        ("AUDIO", "207 OK RECEIVING AUDIO SETTINGS\n"),
        ("LOGLEVEL", "207 OK RECEIVING LOGLEVEL SETTINGS\n"),
    ] {
        for block in [&many, &huge] {
            let ran = session(format!("{command}\n{block}\n.\n{}", speak("x")));
            ran.expect(&[
                READY.as_bytes(),
                opening.as_bytes(),
                b"302 ERROR BAD SYNTAX\n",
                &default_message(),
            ]);
            assert!(ran.calls[0].1 == Settings::default(), "settings changed");
        }
    }
}

#[test]
fn an_oversized_unknown_command_replies_300() {
    replies(
        fill(MAX_INPUT_BYTES + 1) + "\nQUIT\n",
        &format!("300 ERR UNKNOWN COMMAND\n{BYE}"),
    );
}

#[test]
fn deviation_sec007_an_oversized_known_command_replies_300() {
    for prefix in ["DEBUG OFF ", "LIST VOICES "] {
        replies(
            format!("{prefix}{}\nQUIT\n", fill(MAX_INPUT_BYTES)),
            &format!("300 ERR UNKNOWN COMMAND\n{BYE}"),
        );
    }
}

#[test]
fn end_of_input_inside_an_oversized_block_ends_silently() {
    replies(format!("SPEAK\n{}\n", fill(MAX_INPUT_BYTES + 1)), RECEIVING);
}
