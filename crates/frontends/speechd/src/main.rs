//! `sd_dengjen`: Speech Dispatcher starts it and talks to it over stdin and stdout.

#![forbid(unsafe_code)]

use std::io;
use std::process::ExitCode;

use dengjen_speechd::engine::{start_runtime, Engine};
use dengjen_speechd::log_text::escaped;
use dengjen_speechd::voices::voices_dir;

fn main() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sd_dengjen: {}", escaped(&error));
            ExitCode::FAILURE
        }
    }
}

fn serve() -> Result<(), String> {
    let engine = Engine::new(voices_dir()?, start_runtime);
    let stdin = io::BufReader::new(io::stdin());
    dengjen_speechd::run(engine, stdin, io::stdout().lock()).map_err(|error| error.to_string())
}
