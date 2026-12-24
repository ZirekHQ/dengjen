# dengjen-tts-kokoro

Kokoro neural TTS model backend for the dengjen-tts speech synthesis engine.

Loads a Kokoro voice from a config file and runs inference via `ort`, handling vocabulary and voice-style lookup internally.

## Voice files

- The network, the vocabulary and every voice style must be regular files inside the folder of the voice config. A symlink that leaves the folder is refused.
- A network that keeps its weights in a separate file (`.onnx.data`) is refused. Export it as one file.
- The crate reads the whole network into memory, so peak memory during the load rises by about the size of the network file.
- `KokoroModel::from_config`, `Vocab::load` and `VoiceStyles::load` take paths without a voice folder. They apply the same rule to the folder of each file.

## Features

- `espeak`: phonemes for every language preset, through `dengjen-phonemizer`. Without it, `phonemize_text` returns an error, except for Japanese presets with `japanese`.
- `japanese`: phonemes for the `j` presets through `jpreprocess`. It needs a dictionary folder in `DENGJEN_JA_DICT_DIR`.
- `cuda`, `coreml`, `directml`: ONNX Runtime execution providers.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
