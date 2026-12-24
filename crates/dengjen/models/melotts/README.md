# dengjen-tts-melotts

MeloTTS neural TTS model backend for the dengjen-tts speech synthesis engine.

Runs inference via `ort` over phone and tone pairs from a phonemizer, and supports voices with several speakers through a map of speaker names to ids.

## Voice files

- The network must be a regular file inside the folder of the voice config, and the pinyin model folder must be inside it too. A symlink that leaves the folder is refused.
- For the pinyin model folder, only the path of the folder is checked. Symlinks and separate weights inside it are not refused.
- A network that keeps its weights in a separate file (`.onnx.data`) is refused. Export it as one file.
- A network in the ORT format (usually `.ort`) is refused, whatever its file name.
- The crate reads the whole network into memory, so peak memory during the load rises by about the size of the network file.
- `phone_id_map` should give an id to the start (`^`), end (`$`) and blank (`_`) symbols. The crate uses id 0 for a missing one and logs a warning when the voice loads.

## Features

- `espeak`: phonemes for `espeak` voices, through `dengjen-phonemizer`. Without it, `phonemize_text` returns an error for these voices.
- `pinyin`: phonemes for `pinyin` voices, through `dengjen-pinyin-phonemizer`. Without it, these voices do not load.
- `cuda`, `coreml`, `directml`: ONNX Runtime execution providers.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
