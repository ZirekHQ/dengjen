# Hebrew phonemizer

Hebrew grapheme-to-phoneme conversion (diacritization + IPA) for the dengjen-tts speech synthesis engine.

The Nakdimon ONNX model restores the points of words written without them. The crate then converts the pointed text to IPA.

## Behavior

- Restoration works per word. A word is text between whitespace, so punctuation does not split it: in `בַ,דג` the vowel point keeps `דג` unpointed. A word with a vowel point or a shuruk keeps its own points. A written dagesh, shin dot or sin dot stays in every word.
- Fully pointed text runs no model.
- A holam reads `o`, unless the same letter also carries another vowel point.
- A pointed alef or ayin is a glottal stop.
- A word with no sound adds nothing. Text with no sound yields no sentence.

## Tests

```sh
cargo test -p dengjen-hebrew-phonemizer
```

The models in `tests/fixtures` are tiny test models. Set `DENGJEN_NAKDIMON_TEST_MODEL_PATH` to also run the real Nakdimon model.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
