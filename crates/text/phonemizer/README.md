# dengjen-phonemizer

The one place in dengjen-tts that decides which engine turns a language's text into phonemes. Piper, Kokoro and MeloTTS call it for every IPA phonemization instead of calling eSpeak NG directly.

- `backend_for(language)` reads the routing table and returns `Backend::Espeak` or `Backend::Edeng`.
- `text_to_phonemes(text, language)` phonemizes through the backend the table picks.
- `phonemize(backend, text, language)` phonemizes through a backend the caller picked, for a voice that pins one.

Today the table sends Kurmanji (`ku`) to [eDeng](https://github.com/ZirekHQ/eDeng) when the `kurmanji` feature is on, and every other language to eSpeak NG (the `espeak` feature, on by default). Moving a language from eSpeak NG to eDeng is one line in `EDENG_LANGUAGES`, and it changes the phonemes of every voice in that language, so voices trained on eSpeak NG's phonemes need retraining before the move.

Model-specific phonemizers (Hebrew, pinyin, OpenJTalk) do not produce eSpeak-style IPA and stay outside this table.

## Features

- `espeak` (default): eSpeak NG through `dengjen-espeak-phonemizer`. Its engine settings (`set_data_directory`, `library_version`) are re-exported as `dengjen_phonemizer::espeak`.
- `kurmanji`: Kurmanji through eDeng's `edeng-kmr` pack.

A language whose backend is compiled out returns a `PhonemizationError` that names the missing feature.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
