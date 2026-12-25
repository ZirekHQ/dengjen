# Piper phonemizer tests

Files are `piper/phonemize_*.rs` and `phonemize_japanese_env.rs`; shared helpers are in
`piper/phonemize_common/mod.rs`. Test names start with the rule they pin.

## Run

    cargo test --no-default-features --features <set> --test piper phonemize
    cargo test --no-default-features --features japanese --test phonemize_japanese_env

Feature sets: default; `espeak,tashkeel,hebrew,pinyin`; `tashkeel`; `tashkeel,kurmanji`; `japanese`;
`espeak,kurmanji`.

- The `espeak` tests need eSpeak NG data (`DENGJEN_ESPEAKNG_DATA_DIRECTORY`).
- The `japanese` tests need `DENGJEN_JA_DICT_DIR` set to the `naist-jdic` directory from the
  jpreprocess v0.17.0 release (see `.github/workflows/rust-lint.yaml`). They fail without it.
- Hebrew and pinyin use the ONNX fixtures of the two phonemizer crates.

## Add a case

Add a row to the table in the test for the rule, with a literal expected value.

## Not observable through the public API

- The normalized Japanese text itself. Only its pronunciation is visible.
- The moraic-nasal lookahead over `[`, `]`, `#` as distinct from `_`, and the full 29-entry
  private-use table (`gw`, `kw`, `ty`, `dy`, `by`, `py`, `my`, `ny`, `ry`, `hy`, `zy` have no case).
- The exact ID chosen for a substitute, BOS or EOS symbol. Only the dropped-symbol warning is
  visible here; the model fixtures ignore the IDs.
- Label parsing of malformed OpenJTalk labels, and the "voice with no spoken label" branch.
- The panic guard around the dictionary, and a corrupt or wrong-version dictionary.
- The "no Hebrew/pinyin engine was initialized" and "tashkeel engine missing" errors: a loaded
  voice always has the engine it needs.
- A diacritizer that fails to load or to run.
- A non-UTF-8 `hebrew_model_path` or `pinyin_model_dir`: JSON cannot express one.
