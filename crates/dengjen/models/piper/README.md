# dengjen-tts-piper

Implements the [Piper](https://github.com/rhasspy/piper) flavor of [VITS](https://github.com/jaywalnut310/vits/).

Handles model loading and inference using `onnxruntime` via `ort`, including standard Piper VITS graphs (`input`, `input_lengths`, `scales`, optional `sid`) and [Piper-Plus](https://github.com/ayutaz/piper-plus) VITS conditioning inputs (`lid`, `prosody_features`, `speaker_embedding`, `speaker_embedding_mask`) detected from the ONNX session at load time.

Supported `phoneme_type` modes:

- `espeak` (default, requires the `espeak` feature; Arabic diacritization via `tashkeel`)
- `text` (NFD codepoint lookup)
- `hebrew` (requires the `hebrew` feature)
- `pinyin` (requires the `pinyin` feature)
- `kurmanji` (requires the `kurmanji` feature)
- `openjtalk` (Japanese OpenJTalk fullcontext + Kurihara prosody via `jpreprocess`; requires the `japanese` feature and `DENGJEN_JA_DICT_DIR`. When the loaded ONNX graph declares `prosody_features`, `DengjenModel::phonemize_text` appends a tab-separated `a1,a2,a3;...` prosody trailer to each sentence string, while synthesis methods also accept plain untagged phoneme strings.)
- `multilingual` (6-language Piper-Plus `ja`/`en`/`zh`/`es`/`fr`/`pt` VITS voices with Unicode script segmentation, canonical `U+E000..=U+E064` PUA v2 + `ɔɪ`/`œ̃`/`ɐ̃` raw-alias resolution, `lid` selection, and aligned inline `[a1, a2, a3]` prosody trailers; routes `ja` via `japanese` + `DENGJEN_JA_DICT_DIR`, `zh` via `pinyin` + `pinyin_model_dir`, and `en`/`es`/`fr`/`pt` via `espeak`.)

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
