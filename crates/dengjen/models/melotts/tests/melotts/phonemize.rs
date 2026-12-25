//! `phonemize_text` with and without the `espeak` and `pinyin` features.

#[cfg(not(feature = "espeak"))]
mod espeak_disabled {
    use crate::audio::assert_error;
    use crate::common::Voice;
    use dengjen_tts_core::ErrorCategory::Phonemization;

    #[test]
    fn phonemizing_without_the_feature_is_refused() {
        let model = Voice::new("echo").load();
        let message = "MeloTTS espeak phonemization requires the `espeak` feature \
                       (GPL-3.0-or-later, via espeak-ng), but it is disabled";
        for text in ["hello", ""] {
            let error = model.phonemize_text(text).err().unwrap();
            assert_error(&error, Phonemization, message);
        }
    }
}

/// eSpeak output is compared at run time and never stored.
#[cfg(feature = "espeak")]
mod espeak_enabled {
    use crate::common::Voice;
    use dengjen_phonemizer::{phonemize, Backend};
    use dengjen_tts_core::ErrorCategory::Phonemization;
    use serde_json::json;

    fn model(voice: &str) -> crate::common::Model {
        let phonemizer = json!({"type": "espeak", "voice": voice});
        Voice::new("echo").set("phonemizer", phonemizer).load()
    }

    fn assert_wraps_espeak(voice: &str, text: &str) -> usize {
        let direct = phonemize(Backend::Espeak, text, voice).unwrap().to_vec();
        let expected: Vec<String> = direct.iter().map(|s| format!("{s}:_")).collect();
        let actual = model(voice).phonemize_text(text).unwrap().to_vec();
        assert_eq!(actual, expected, "{voice} {text:?}");
        actual.len()
    }

    #[test]
    fn each_sentence_is_one_token_without_a_tone() {
        assert_eq!(assert_wraps_espeak("en-us", "Hello there."), 1);
        assert_eq!(assert_wraps_espeak("en-us", "One. Two? Three!"), 3);
        assert_wraps_espeak("en-us", "");
    }

    #[test]
    fn the_voice_of_the_config_is_used() {
        assert_wraps_espeak("de", "Guten Tag.");
        assert_wraps_espeak("ku", "Xwendekar 3,5 pirt\u{fb}k xwendin.");
    }

    #[test]
    fn an_unknown_voice_fails_with_the_phonemizer_error() {
        let voice = "not-a-real-language-code";
        let direct = phonemize(Backend::Espeak, "hello", voice).err().unwrap();
        let error = model(voice).phonemize_text("hello").err().unwrap();
        assert_eq!(error.category(), Phonemization);
        assert_eq!(error.to_string(), direct.to_string());
    }
}

/// The G2PW folder is synthetic: its dictionary alone decides every reading.
#[cfg(feature = "pinyin")]
mod pinyin_enabled {
    use crate::audio::{assert_error, echoed, speak, SCALES};
    use crate::common::{fixture, Model, Voice};
    use dengjen_tts_core::ErrorCategory::{Inference, Phonemization};
    use serde_json::json;

    const CHARACTERS: &str = "你\tㄋㄧ3\n好\tㄏㄠ3\n中\tㄓㄨㄥ1\n饿\tㄜ4\n嗯\tㄫ\n";
    const SYLLABLES: &str = r#"{"ㄋㄧ":"ni","ㄏㄠ":"hao","ㄓㄨㄥ":"zhong","ㄜ":"e"}"#;
    const TOKENIZER: &str = r###"{"version":"1.0","truncation":null,"padding":null,
        "added_tokens":[],"normalizer":null,"pre_tokenizer":null,"post_processor":null,
        "decoder":null,"model":{"type":"WordPiece","unk_token":"[UNK]",
        "continuing_subword_prefix":"##","max_input_chars_per_word":100,
        "vocab":{"[CLS]":2,"[SEP]":3,"[UNK]":4}}}"###;

    fn pinyin_voice() -> Voice {
        let phonemizer = json!({"type": "pinyin", "model_dir": "g2pw"});
        let voice = Voice::new("echo").set("phonemizer", phonemizer);
        std::fs::create_dir(voice.path("g2pw")).unwrap();
        for (name, body) in [
            ("MONOPHONIC_CHARS.txt", CHARACTERS),
            ("POLYPHONIC_CHARS.txt", ""),
            ("char_bopomofo_dict.json", "{}"),
            ("bopomofo_to_pinyin_wo_tune_dict.json", SYLLABLES),
            ("tokenizer.json", TOKENIZER),
        ] {
            voice.write(&format!("g2pw/{name}"), body.as_bytes());
        }
        let network = fixture("g2pw_ignores_mask.onnx");
        std::fs::copy(network, voice.path("g2pw/g2pw.onnx")).unwrap();
        voice
    }

    fn assert_reads(model: &Model, text: &str, expected: &[&str]) {
        let actual = model.phonemize_text(text).unwrap().to_vec();
        assert_eq!(actual, expected, "input {text:?}");
    }

    #[test]
    fn a_syllable_is_an_initial_and_a_finale_with_the_tone() {
        let model = pinyin_voice().load();
        assert_reads(&model, "你好", &["n:3\ni:3\nh:3\nao:3"]);
        assert_reads(&model, "中", &["zh:1\nong:1"]);
        assert_reads(&model, "饿", &["e:4"]);
    }

    #[test]
    fn punctuation_and_other_readings_pass_through_without_a_tone() {
        let model = pinyin_voice().load();
        assert_reads(&model, "饿，嗯。", &["e:4\n，:_\nㄫ:_\n。:_"]);
    }

    #[test]
    fn each_sentence_is_its_own_string() {
        let model = pinyin_voice().load();
        assert_reads(
            &model,
            "饿！中？饿",
            &["e:4\n！:_", "zh:1\nong:1\n？:_", "e:4"],
        );
        assert_reads(&model, "", &[]);
    }

    #[test]
    fn a_letter_without_a_reading_is_an_error() {
        let error = pinyin_voice().load().phonemize_text("饿a").err().unwrap();
        assert_error(&error, Phonemization, "No Mandarin reading for 'a'");
    }

    #[test]
    fn rule023_phonemized_text_is_spoken_with_its_tones() {
        let phones = json!({"^": [1], "$": [2], "_": [3], "zh": [8], "ong": [9]});
        let model = pinyin_voice().set("phone_id_map", phones).load();
        let sentence = model.phonemize_text("中").unwrap().to_vec().remove(0);
        let expected = echoed(&[1, 8, 3, 9, 3, 2], &[20, 21, 20, 21, 20, 20], 0, SCALES);
        assert_eq!(speak(&model, &sentence), expected);
    }

    #[test]
    fn a_model_folder_without_its_files_does_not_load() {
        for (file, category) in [
            ("MONOPHONIC_CHARS.txt", Phonemization),
            ("tokenizer.json", Inference),
        ] {
            let voice = pinyin_voice();
            std::fs::remove_file(voice.path(&format!("g2pw/{file}"))).unwrap();
            assert_eq!(voice.load_error().category(), category, "{file}");
        }
    }
}
