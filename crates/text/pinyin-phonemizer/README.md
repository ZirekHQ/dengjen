# Pinyin phonemizer

Mandarin pinyin grapheme-to-phoneme conversion for the dengjen-tts speech synthesis engine.

Resolves each character's pinyin via dictionary lookup, routing configured polyphonic characters through a G2PW ONNX model to disambiguate them, then maps bopomofo output to pinyin.

## Behavior

- Numbers, percentages, Celsius temperatures and currency amounts are spelled in Chinese before conversion.
- A hyphen between two numbers reads as `到`, also when the same word or currency sign follows both (`20度-30度`, `5€-10€`). A longer chain, such as a date, has no range word.
- A phone number made of an area code (three or more digits, starting with zero) and one number reads digit by digit (`010-62781234`).
- A hyphen straight after a letter or Chinese character joins a name, so `歼-20` reads as
  `歼-二十`. It reads as minus when the number has `%`, `℃`, a currency sign, `百`, `千`, `万`
  or `亿`, or is followed by a currency sign, `度`, `元`, `美元`, `欧元`, `英镑` or `摄氏度`. It also reads as minus after
  `气温`, `温度`, `为`, `是`, `到`, `至`, `约`, `从`, `零下` or `亏损`, with or without `了`.
  `华为` is a name, not the value word `为`.
- Any other hyphen before a number reads as minus.
- Comma groups of three (`1,000`) are one number. Full-width digits read like ASCII digits.
- `¥`, `$`, `€` and `£` are read after the amount.
- `。`, `！`, `？`, `!` and `?` end a sentence.
- A letter, digit or currency sign without a Mandarin reading is a phonemization error. Unlisted punctuation is dropped.

## Tests

```sh
cargo test -p dengjen-pinyin-phonemizer
```

The models in `tests/fixtures` are tiny test models. Set `DENGJEN_PINYIN_TEST_MODEL_DIR` to a model directory to also run the real G2PW model.

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
