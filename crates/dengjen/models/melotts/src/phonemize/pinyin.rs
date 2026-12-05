#[cfg(not(feature = "pinyin"))]
pub(super) use disabled::{create_pinyin_backend, pinyin_phone_tone_pairs, PinyinBackend};
#[cfg(feature = "pinyin")]
pub(super) use enabled::{create_pinyin_backend, pinyin_phone_tone_pairs, PinyinBackend};

#[cfg(feature = "pinyin")]
mod enabled {
    use dengjen_tts_core::DengjenResult;

    pub(crate) type PinyinBackend = dengjen_pinyin_phonemizer::PinyinEngine;

    pub(crate) fn create_pinyin_backend(
        model_dir: &std::path::Path,
    ) -> DengjenResult<PinyinBackend> {
        dengjen_pinyin_phonemizer::create_pinyin_engine(model_dir)
    }

    pub(crate) fn pinyin_phone_tone_pairs(
        engine: &PinyinBackend,
        text: &str,
    ) -> DengjenResult<Vec<Vec<(String, String)>>> {
        let token_sentences = dengjen_pinyin_phonemizer::text_to_pinyin_tokens(engine, text)?;
        Ok(token_sentences
            .into_iter()
            .map(|tokens| {
                tokens
                    .into_iter()
                    .flat_map(|token| match token {
                        dengjen_pinyin_phonemizer::PinyinToken::Syllable {
                            initial,
                            finale,
                            tone,
                        } => {
                            let tone_symbol = tone.to_string();
                            let mut pairs = Vec::new();
                            if !initial.is_empty() {
                                pairs.push((initial, tone_symbol.clone()));
                            }
                            pairs.push((finale, tone_symbol));
                            pairs
                        }
                        dengjen_pinyin_phonemizer::PinyinToken::Passthrough(s) => {
                            vec![(s, "_".to_string())]
                        }
                        // `PinyinToken` is #[non_exhaustive]; a token kind this crate predates
                        // yields no phones and no error.
                        _ => Vec::new(),
                    })
                    .collect()
            })
            .collect())
    }
}

#[cfg(not(feature = "pinyin"))]
mod disabled {
    use dengjen_tts_core::{DengjenError, DengjenResult};

    pub(crate) type PinyinBackend = ();

    pub(crate) fn create_pinyin_backend(
        _model_dir: &std::path::Path,
    ) -> DengjenResult<PinyinBackend> {
        Err(missing_feature())
    }

    pub(crate) fn pinyin_phone_tone_pairs(
        _engine: &PinyinBackend,
        _text: &str,
    ) -> DengjenResult<Vec<Vec<(String, String)>>> {
        Err(missing_feature())
    }

    fn missing_feature() -> DengjenError {
        DengjenError::PhonemizationError(
            "MeloTTS pinyin phonemization requires the `pinyin` feature, but it is disabled"
                .to_string(),
        )
    }
}
