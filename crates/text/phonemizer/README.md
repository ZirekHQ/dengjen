# dengjen-phonemizer

The one place in dengjen-tts that decides which engine turns a language's text into phonemes. Piper, Kokoro and MeloTTS call it for every IPA phonemization instead of calling eSpeak NG directly. A Piper voice pins eDeng with `"phoneme_type": "edeng"` or `"kurmanji"`, and a `ku` voice pins eSpeak NG with `"kurmanji_use_espeak": true`; other `espeak` voices follow the routing table. Kokoro and MeloTTS pin `Backend::Espeak`, because their models expect phonemes converted from eSpeak NG's output and their manifests have no way to choose eDeng.

- `backend_for(language)` reads the routing table and returns `Backend::Espeak` or `Backend::Edeng`.
- `text_to_phonemes(text, language)` phonemizes through the backend the table picks.
- `phonemize(backend, text, language)` phonemizes through a backend the caller picked, for a voice that pins one.

Today the table sends Kurmanji (`ku`) to [eDeng](https://github.com/ZirekHQ/eDeng) when the `kurmanji` feature is on, and every other language to eSpeak NG (the `espeak` feature, on by default). To let voices use eDeng for a new language, load its language pack in `edeng_phonemes` (behind its own feature); a voice that pins `Backend::Edeng` then uses it. To move the language from eSpeak NG completely, also list it in `EDENG_LANGUAGES`. That changes the phonemes of every voice that follows the table in that language, so a voice trained on eSpeak NG's phonemes must be retrained first.

This crate takes no caller-supplied word list. A Rust caller that needs its own Kurmanji pronunciations calls eDeng directly: load `edeng_kmr::phonemizer()`, parse the list with `parse_lexicon`, then pass the result to `with_lexicon`. Each step returns a `Result`.

Model-specific phonemizers (Hebrew, pinyin, OpenJTalk) do not produce eSpeak-style IPA and stay outside this table.

## Features

- `espeak` (default): eSpeak NG through `dengjen-espeak-phonemizer`. Its engine settings (`set_data_directory`, `library_version`) are re-exported as `dengjen_phonemizer::espeak`.
- `kurmanji`: Kurmanji through eDeng's `edeng-kmr` pack.

A language whose backend is compiled out returns a `PhonemizationError` that names the missing feature.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
