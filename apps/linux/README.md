# Dengjen for Linux

A GTK 4 app that reads text aloud with Dengjen's Kurmanji voices, for anyone, not only screen
reader users. Paste or type text, open a `.txt`, Markdown or HTML file, or read whatever is on
the clipboard. The sentence being read is highlighted, and the whole text can be saved as a WAV
file.

It lives in its own cargo workspace so GTK and ALSA stay out of the engine's builds.

## Voices

The app uses the Piper voices `dengjen voices install` puts in `~/.local/share/dengjen/voices`
(or `DENGJEN_VOICES_DIR`):

```sh
dengjen voices install ku_TR-berfin_renas-medium
```

When neither `DENGJEN_VOICES_DIR` nor a home data folder is set, the app lists no voices.
When no voice is installed, a banner shows the install command above. When the voices folder
exists but the app cannot read it, the banner names the folder and the error instead.

## Build and run

Needs GTK 4.12, libadwaita 1.4 and ALSA headers:

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev libasound2-dev
cargo run --release
```

That downloads ONNX Runtime at build time. To use a system ONNX Runtime instead, build with
`--features ort-dylib` and point `ORT_DYLIB_PATH` at `libonnxruntime.so`.

The app starts ONNX Runtime when it opens. If ONNX Runtime cannot start, a banner shows the
error, and Play, Previous, Next, Read clipboard and Save stay disabled. Opening a file and
editing text still work.

## Keys

| Key | Action |
|---|---|
| F5 | Play or pause |
| Escape | Stop |
| Alt+Left, Alt+Right | Previous or next sentence |
| Ctrl+O | Open a file |
| Ctrl+Shift+V | Read the clipboard |
| Ctrl+S | Save as audio |

Reading starts at the sentence under the caret. A new voice is used from the next time
reading starts or moves to another sentence with the buttons. A speed or pitch change applies
to the reading in progress, from the next sentence synthesized; the sentence already queued
behind the current one keeps the old setting. Saving runs on its own thread with its own copy of the voice, so reading goes on during a save, and saving works
on a machine with no audio device. A failed save shows the error and leaves reading alone.

## Tests

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The engine tests need a Piper voice: point `DENGJEN_GTK_TEST_VOICES_DIR` at a voices folder
that holds `ku_TR-berfin_renas-medium`. Without it they print a skip notice and pass; with it
set to a folder that does not load, they fail.
