# dengjen-tts-piper

Implements the [Piper](https://github.com/rhasspy/piper) flavor of [VITS](https://github.com/jaywalnut310/vits/).

Handles model loading and inference using `onnxruntime` via `ort`, including standard Piper VITS graphs (`input`, `input_lengths`, `scales`, optional `sid`) and [Piper-Plus](https://github.com/ayutaz/piper-plus) VITS conditioning inputs (`lid`, `prosody_features`, `speaker_embedding`, `speaker_embedding_mask`) detected from the ONNX session at load time.

## Network files

- Each network must be one regular file. A symlink that leaves the network's folder is refused. `from_config_path` reads each network from the folder of its voice config; `VitsModel::new` takes the network path from the caller.
- A network that keeps its weights in a separate file (`.onnx.data`) is refused. Export it as one file.
- A network in the ORT format (usually `.ort`) is refused, whatever its file name.
- The crate reads the whole file into memory, so peak memory during the load rises by about the size of the largest network file.

## Phonemizers

Supported `phoneme_type` modes:

- `espeak` (default, requires the `espeak` feature; Arabic diacritization via `tashkeel`). Text goes through `dengjen-phonemizer`, so a language it routes to eDeng is read by eDeng.
- `text` (NFD codepoint lookup)
- `hebrew` (requires the `hebrew` feature)
- `pinyin` (requires the `pinyin` feature)
- `kurmanji` (eDeng's Kurmanji pack through `dengjen-phonemizer`; requires the `kurmanji` feature). An `espeak` voice whose `espeak.voice` is `ku` uses it too, unless the config sets `"kurmanji_use_espeak": true`.
- `openjtalk` (Japanese OpenJTalk fullcontext + Kurihara prosody via `jpreprocess`; requires the `japanese` feature and `DENGJEN_JA_DICT_DIR`. When the loaded ONNX graph declares `prosody_features`, `DengjenModel::phonemize_text` appends a tab-separated `a1,a2,a3;...` prosody trailer to each sentence string, while synthesis methods also accept plain untagged phoneme strings.)
- `multilingual` (6-language `ja`/`en`/`zh`/`es`/`fr`/`pt` Piper-Plus G2P with Unicode script segmentation, canonical PUA `U+E000..=U+E064` + legacy raw IPA `ɔɪ`/`œ̃`/`ɐ̃` token mappings, `[BOS, PAD, p_1, PAD, ..., EOS]` framing, and aligned `[a1, a2, a3]` prosody trailers when `prosody_features` is declared; routes `ja` via `jpreprocess` (`japanese` feature + `DENGJEN_JA_DICT_DIR`), `zh` via `dengjen-pinyin-phonemizer` (`pinyin` feature + `pinyin_model_dir`), and `en`/`es`/`fr`/`pt` via `dengjen-phonemizer`.)

## Support

This crate is part of [Zirek](https://github.com/ZirekHQ). 💖 [Support on Open Collective](https://opencollective.com/zirek)
