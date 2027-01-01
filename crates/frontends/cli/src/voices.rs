use crate::terminal::{drives_terminal, printable};
use clap::{Args, Subcommand};
use dengjen_voices::{
    language_matches, resolve_voices_dir, Config, InstalledVoice, Progress, UreqTransport, Voice,
    VoiceError, VoiceManager, PIPER_CATALOGUE_URL, PIPER_FILES_BASE_URL, PIPER_MODEL_TYPE,
    STT_MODEL_TYPE, VOICES_DIR_ENV,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

type Manager = VoiceManager<UreqTransport>;

#[derive(Args)]
pub struct Location {
    /// Voices directory (default: the platform data dir, `dengjen/voices`)
    #[arg(long, env = VOICES_DIR_ENV, global = true)]
    voices_dir: Option<PathBuf>,
    /// Manage speech recognition models instead of Piper voices
    #[arg(long, global = true)]
    speech_models: bool,
    /// Catalogue URL (default: the Piper catalogue; unused with --speech-models)
    #[arg(
        long,
        env = "DENGJEN_CATALOGUE_URL",
        hide_env_values = true,
        global = true
    )]
    catalogue_url: Option<String>,
    /// Base URL the catalogue's file paths resolve against
    /// (default: the Piper voices, or the speech model release)
    #[arg(
        long,
        env = "DENGJEN_FILES_BASE_URL",
        hide_env_values = true,
        global = true
    )]
    files_base_url: Option<String>,
}

#[derive(Subcommand)]
pub enum VoicesCommand {
    /// List catalogue voices (default)
    List {
        #[arg(long)]
        lang: Option<String>,
        /// Show only installed voices
        #[arg(long)]
        installed: bool,
        /// Print a JSON array
        #[arg(long)]
        json: bool,
    },
    /// Download and install a voice
    Install { key: String },
    /// Remove an installed voice
    Remove { key: String },
    /// Re-download the catalogue
    Refresh,
}

fn voices_dir_from(
    explicit: Option<PathBuf>,
    env: Option<PathBuf>,
    data_dir: Option<PathBuf>,
) -> Result<PathBuf, String> {
    resolve_voices_dir(explicit, env, data_dir)
        .ok_or_else(|| "cannot locate a data directory; pass --voices-dir".to_owned())
}

pub fn voices_dir(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    voices_dir_from(
        explicit,
        std::env::var_os(VOICES_DIR_ENV).map(PathBuf::from),
        dirs::data_dir(),
    )
}

pub fn installed_config_path(voices_dir: &Path, key: &str) -> Option<PathBuf> {
    dengjen_voices::installed_config_path(voices_dir, PIPER_MODEL_TYPE, key)
}

pub fn exit_code(error: &VoiceError) -> u8 {
    match error {
        VoiceError::Busy(_) => 2,
        _ => 1,
    }
}

/// Empty speech URLs leave the manager on its built-in catalogue and release URL.
fn config(location: &Location, voices_dir: PathBuf) -> Config {
    let (model_type, catalogue_url, files_base_url) = match location.speech_models {
        true => (STT_MODEL_TYPE, "", ""),
        false => (PIPER_MODEL_TYPE, PIPER_CATALOGUE_URL, PIPER_FILES_BASE_URL),
    };
    let or_default =
        |url: &Option<String>, default: &str| url.clone().unwrap_or_else(|| default.to_owned());
    Config {
        voices_dir,
        model_type: model_type.to_owned(),
        catalogue_url: or_default(&location.catalogue_url, catalogue_url),
        files_base_url: or_default(&location.files_base_url, files_base_url),
    }
}

fn manager(location: &Location) -> Result<Manager, String> {
    let voices_dir = voices_dir(location.voices_dir.clone())?;
    std::fs::create_dir_all(&voices_dir)
        .map_err(|error| format!("cannot create {}: {error}", voices_dir.display()))?;
    VoiceManager::new(config(location, voices_dir), UreqTransport::new())
        .map_err(|error| error.to_string())
}

/// `json` with the characters that can drive the terminal written as JSON escapes, so the value it
/// holds is unchanged.
fn terminal_json(json: &str) -> String {
    json.chars()
        .map(|c| match drives_terminal(c) {
            true => json_escape(c),
            false => c.to_string(),
        })
        .collect()
}

fn json_escape(c: char) -> String {
    c.encode_utf16(&mut [0; 2])
        .iter()
        .map(|unit| format!("\\u{unit:04x}"))
        .collect()
}

fn damaged_line(key: &str, speech_models: bool) -> String {
    let key = printable(key);
    let flag = if speech_models {
        "--speech-models "
    } else {
        ""
    };
    format!("{key}: damaged (files missing); run `voices {flag}install {key}` to repair it")
}

fn ensure_catalogue(manager: &Manager) -> Result<(), VoiceError> {
    manager
        .load_cached_catalogue()
        .or_else(|error| match error {
            VoiceError::NoCatalogue => manager.fetch_catalogue(),
            other => Err(other),
        })
        .map(|_| ())
}

fn size_label(bytes: u64) -> String {
    match bytes / (1024 * 1024) {
        0 => format!("{} KiB", bytes / 1024),
        mib => format!("{mib} MiB"),
    }
}

fn render_json(voices: &[Voice], installed: &HashSet<String>) -> String {
    let rows = voices.iter().map(|voice| {
        serde_json::json!({
            "key": voice.key,
            "name": voice.name,
            "language": voice.language.code,
            "quality": voice.quality,
            "speakers": voice.num_speakers,
            "bytes": voice.total_bytes(),
            "installed": installed.contains(&voice.key),
            "supported": voice.unsupported_phoneme_type().is_none(),
        })
    });
    serde_json::Value::Array(rows.collect()).to_string()
}

fn table_marks(voice: &Voice, installed: &HashSet<String>) -> String {
    [
        (installed.contains(&voice.key), "\tinstalled"),
        (voice.unsupported_phoneme_type().is_some(), "\tunsupported"),
    ]
    .into_iter()
    .filter_map(|(applies, mark)| applies.then_some(mark))
    .collect()
}

fn render_table(voices: &[Voice], installed: &HashSet<String>) -> String {
    voices
        .iter()
        .map(|voice| {
            format!(
                "{}\t{}\t{}\t{}{}",
                printable(&voice.key),
                printable(&voice.language.code),
                printable(&voice.quality),
                size_label(voice.total_bytes()),
                table_marks(voice, installed)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_installed_table(voices: &[InstalledVoice]) -> String {
    voices
        .iter()
        .map(|voice| {
            format!(
                "{}\t{}\t{}",
                printable(&voice.key),
                printable(&voice.language),
                printable(&voice.description)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn cancel_flag() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let handler = Arc::clone(&flag);
    // The first signal only stops the install between reads; a second exits at once, so a
    // stalled download cannot trap the user.
    let _ = ctrlc::set_handler(move || {
        if handler.swap(true, Ordering::SeqCst) {
            std::process::exit(130);
        }
    });
    flag
}

fn progress_line(progress: Progress, terminal: bool) -> Option<String> {
    let Progress { done, total } = progress;
    let rewind = if terminal { "\r" } else { "" };
    match (terminal, done >= total) {
        (true, false) => Some(format!("{rewind}{done}/{total} bytes")),
        (_, true) => Some(format!("{rewind}{done}/{total} bytes\n")),
        (false, false) => None,
    }
}

fn install(manager: &Manager, key: &str) -> Result<(), VoiceError> {
    ensure_catalogue(manager)?;
    let cancelled = cancel_flag();
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let mut on_progress = |p: Progress| {
        if let Some(line) = progress_line(p, terminal) {
            eprint!("{line}");
        }
    };
    manager.install(key, &mut on_progress, &|| cancelled.load(Ordering::SeqCst))
}

fn print_rows(json: bool, json_text: String, table_text: String) {
    match (json, table_text.is_empty()) {
        (true, _) => println!("{}", terminal_json(&json_text)),
        (false, false) => println!("{table_text}"),
        (false, true) => {}
    }
}

fn list_installed(
    manager: &Manager,
    lang: Option<&str>,
    json: bool,
    speech_models: bool,
) -> Result<(), VoiceError> {
    let inventory = manager.inventory()?;
    let voices: Vec<InstalledVoice> = inventory
        .installed
        .into_iter()
        .filter(|voice| lang.is_none_or(|lang| language_matches(&voice.language, lang)))
        .collect();
    for key in inventory.damaged {
        eprintln!("{}", damaged_line(&key, speech_models));
    }
    let rows = voices.iter().map(|voice| {
        serde_json::json!({
            "key": voice.key,
            "name": voice.name,
            "language": voice.language,
            "description": voice.description,
        })
    });
    print_rows(
        json,
        serde_json::Value::Array(rows.collect()).to_string(),
        render_installed_table(&voices),
    );
    Ok(())
}

fn list(
    manager: &Manager,
    lang: Option<&str>,
    installed_only: bool,
    json: bool,
    speech_models: bool,
) -> Result<(), VoiceError> {
    if installed_only {
        return list_installed(manager, lang, json, speech_models);
    }
    ensure_catalogue(manager)?;
    let voices = manager.list(lang)?;
    let installed: HashSet<String> = manager.installed()?.into_iter().map(|v| v.key).collect();
    print_rows(
        json,
        render_json(&voices, &installed),
        render_table(&voices, &installed),
    );
    Ok(())
}

fn dispatch(
    manager: &Manager,
    command: VoicesCommand,
    speech_models: bool,
) -> Result<(), VoiceError> {
    match command {
        VoicesCommand::List {
            lang,
            installed,
            json,
        } => list(manager, lang.as_deref(), installed, json, speech_models),
        VoicesCommand::Install { key } => install(manager, &key),
        VoicesCommand::Remove { key } => manager.remove(&key),
        VoicesCommand::Refresh => manager
            .fetch_catalogue()
            .map(|count| println!("{count} voices")),
    }
}

fn fail(message: impl std::fmt::Display, code: u8) -> ExitCode {
    eprintln!("error: {}", printable(&message.to_string()));
    ExitCode::from(code)
}

pub fn run(location: &Location, command: Option<VoicesCommand>) -> ExitCode {
    let command = command.unwrap_or(VoicesCommand::List {
        lang: None,
        installed: false,
        json: false,
    });
    match manager(location) {
        Err(message) => fail(message, 1),
        Ok(manager) => match dispatch(&manager, command, location.speech_models) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error, exit_code(&error)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dengjen_voices::VoiceError;

    #[test]
    fn busy_maps_to_exit_code_2_and_everything_else_to_1() {
        assert_eq!(exit_code(&VoiceError::Busy("ku".into())), 2);
        assert_eq!(exit_code(&VoiceError::Cancelled), 1);
        assert_eq!(exit_code(&VoiceError::NoCatalogue), 1);
    }

    #[test]
    fn explicit_voices_dir_wins_over_default() {
        let dir = voices_dir(Some("/x/voices".into())).unwrap();
        assert_eq!(dir, std::path::PathBuf::from("/x/voices"));
    }

    #[test]
    fn installed_config_path_requires_config_and_model() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("piper").join("ku");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ku.onnx.json"), "{}").unwrap();
        assert_eq!(installed_config_path(tmp.path(), "ku"), None);
        std::fs::write(dir.join("ku.onnx"), "").unwrap();
        assert_eq!(
            installed_config_path(tmp.path(), "ku"),
            Some(dir.join("ku.onnx.json"))
        );
    }

    #[test]
    fn voices_dir_resolution_fails_without_any_source() {
        assert!(voices_dir_from(None, None, None).is_err());
        assert_eq!(
            voices_dir_from(None, None, Some("/d".into())).unwrap(),
            std::path::PathBuf::from("/d/dengjen/voices")
        );
        assert_eq!(
            voices_dir_from(None, Some("/e".into()), Some("/d".into())).unwrap(),
            std::path::PathBuf::from("/e")
        );
    }

    #[test]
    fn size_label_uses_the_unit_that_keeps_small_voices_visible() {
        assert_eq!(size_label(400 * 1024), "400 KiB");
        assert_eq!(size_label(63 * 1024 * 1024 + 5), "63 MiB");
    }

    #[test]
    fn progress_lines_overwrite_on_a_terminal_and_print_once_otherwise() {
        let mid = Progress { done: 1, total: 4 };
        let end = Progress { done: 4, total: 4 };
        assert_eq!(progress_line(mid, true).as_deref(), Some("\r1/4 bytes"));
        assert_eq!(progress_line(mid, false), None);
        assert_eq!(progress_line(end, false).as_deref(), Some("4/4 bytes\n"));
        assert_eq!(progress_line(end, true).as_deref(), Some("\r4/4 bytes\n"));
    }

    #[test]
    fn the_repair_hint_names_the_catalogue_the_voice_came_from() {
        assert_eq!(
            damaged_line("m", true),
            "m: damaged (files missing); run `voices --speech-models install m` to repair it"
        );
    }

    #[test]
    fn control_characters_in_catalogue_text_are_printed_escaped() {
        let voice = Voice {
            key: "k".into(),
            name: "n".into(),
            language: dengjen_voices::Language {
                code: "ku\x1b[2J".into(),
                family: String::new(),
                name_english: String::new(),
                name_native: String::new(),
                country_english: String::new(),
            },
            quality: "low\nfake\trow".into(),
            num_speakers: 1,
            phoneme_type: None,
            files: Vec::new(),
        };
        assert_eq!(
            render_table(&[voice], &HashSet::new()),
            "k\tku\\u{1b}[2J\tlow\\nfake\\trow\t0 KiB"
        );
    }

    fn listed(key: &str, phoneme_type: Option<&str>) -> Voice {
        Voice {
            key: key.into(),
            name: "n".into(),
            language: dengjen_voices::Language {
                code: "st".into(),
                family: String::new(),
                name_english: String::new(),
                name_native: String::new(),
                country_english: String::new(),
            },
            quality: "low".into(),
            num_speakers: 1,
            phoneme_type: phoneme_type.map(str::to_owned),
            files: Vec::new(),
        }
    }

    #[test]
    fn an_unsupported_voice_is_marked_in_both_list_formats() {
        let voices = [
            listed("a", Some("rules")),
            listed("b", None),
            listed("c", Some("rules")),
        ];
        let installed = HashSet::from(["c".to_owned()]);

        assert_eq!(
            render_table(&voices, &installed),
            "a\tst\tlow\t0 KiB\tunsupported\n\
             b\tst\tlow\t0 KiB\n\
             c\tst\tlow\t0 KiB\tinstalled\tunsupported"
        );
        let rows: serde_json::Value =
            serde_json::from_str(&render_json(&voices, &installed)).unwrap();
        assert_eq!(rows[0]["supported"], false);
        assert_eq!(rows[1]["supported"], true);
        assert_eq!(rows[2]["supported"], false);
    }

    #[test]
    fn control_characters_in_installed_voice_text_are_printed_escaped() {
        let voice = InstalledVoice {
            key: "k\r".into(),
            model_type: "piper".into(),
            name: "n".into(),
            language: "ku".into(),
            description: "\u{9b}31m Kurdî".into(),
        };
        assert_eq!(
            render_installed_table(&[voice]),
            "k\\r\tku\t\\u{9b}31m Kurdî"
        );
    }

    #[test]
    fn bidirectional_controls_are_printed_escaped() {
        assert_eq!(
            printable("a\u{202e}b\u{2066}c\u{200f}"),
            "a\\u{202e}b\\u{2066}c\\u{200f}"
        );
    }

    #[test]
    fn invisible_characters_are_printed_escaped() {
        let text = "a\u{ad}\u{180e}\u{200b}\u{2028}\u{2060}\u{feff}\u{fff9}\u{e0041}b";
        assert_eq!(
            printable(text),
            r"a\u{ad}\u{180e}\u{200b}\u{2028}\u{2060}\u{feff}\u{fff9}\u{e0041}b"
        );
    }

    #[test]
    fn the_joiners_that_spelling_needs_are_printed_as_they_are() {
        let text = "می\u{200c}خواهم क्\u{200d}ष";
        assert_eq!(printable(text), text);
    }

    #[test]
    fn json_escapes_a_character_above_ffff_as_a_surrogate_pair() {
        let text = serde_json::json!(["a\u{e0041}"]).to_string();
        let printed = terminal_json(&text);
        assert_eq!(printed, r#"["a\udb40\udc41"]"#);
        assert_eq!(
            serde_json::from_str::<Vec<String>>(&printed).unwrap(),
            ["a\u{e0041}"]
        );
    }

    #[test]
    fn json_escapes_the_characters_that_drive_a_terminal() {
        let text = serde_json::json!(["a\u{7f}\u{9b}\u{202e}ê"]).to_string();
        assert_eq!(terminal_json(&text), "[\"a\\u007f\\u009b\\u202eê\"]");
    }

    #[test]
    fn a_damaged_key_is_printed_escaped() {
        assert!(damaged_line("m\x07", false).starts_with("m\\u{7}: damaged"));
    }

    #[test]
    fn list_json_of_no_voices_is_an_empty_array() {
        assert_eq!(render_json(&[], &HashSet::new()), "[]");
    }
}
