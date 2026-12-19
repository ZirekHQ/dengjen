use dengjen_pinyin_phonemizer::{
    create_pinyin_engine, text_to_pinyin_phonemes, text_to_pinyin_tokens, PinyinEngine, PinyinToken,
};
use dengjen_tts_core::DengjenError;
use std::path::PathBuf;
use tempfile::TempDir;

pub const LABELS: usize = 128;
pub const CONTEXT_FIRST_ID: usize = 10;

const IDENTITY_CHARS: &str =
    "零一二三四五六七八九十百千万点度下负分之到元美欧英镑气温他说好走吧用中国年个人从是价";

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}.onnx"))
}

pub fn context_char(index: usize) -> char {
    char::from_u32(0x5000 + index as u32).expect("valid scalar")
}

pub fn label(index: usize) -> String {
    format!("<{index:03}>")
}

pub struct ModelDir {
    pub model: &'static str,
    pub monophonic: String,
    pub polyphonic: String,
    pub char_bopomofo: String,
    pub bopomofo_to_pinyin: String,
    pub special_tokens: bool,
}

impl ModelDir {
    /// Every listed Chinese character reads as itself, so phoneme output is the normalized text.
    pub fn identity() -> Self {
        Self {
            model: "ignores_mask",
            monophonic: IDENTITY_CHARS
                .chars()
                .map(|c| format!("{c}\t{c}\n"))
                .collect(),
            polyphonic: String::new(),
            char_bopomofo: "{}".to_string(),
            bopomofo_to_pinyin: "{}".to_string(),
            special_tokens: true,
        }
    }

    /// `行` has candidates 3 and 7; `长` owns every label so the label table is 128 wide.
    pub fn polyphonic(model: &'static str) -> Self {
        let mut polyphonic = format!("行\t{}\n行\t{}\n", label(3), label(7));
        for index in 0..LABELS {
            polyphonic.push_str(&format!("长\t{}\n", label(index)));
        }
        Self {
            model,
            monophonic: (0..100)
                .map(|i| format!("{}\t.\n", context_char(i)))
                .collect(),
            polyphonic,
            ..Self::identity()
        }
    }

    pub fn write(&self) -> TempDir {
        let dir = tempfile::tempdir().expect("temp dir");
        let put = |name: &str, body: &str| {
            std::fs::write(dir.path().join(name), body).expect("write model file");
        };
        put("MONOPHONIC_CHARS.txt", &self.monophonic);
        put("POLYPHONIC_CHARS.txt", &self.polyphonic);
        put("char_bopomofo_dict.json", &self.char_bopomofo);
        put(
            "bopomofo_to_pinyin_wo_tune_dict.json",
            &self.bopomofo_to_pinyin,
        );
        put("tokenizer.json", &tokenizer_json(self.special_tokens));
        std::fs::copy(fixture(self.model), dir.path().join("g2pw.onnx"))
            .unwrap_or_else(|e| panic!("missing fixture {}: {e}", self.model));
        dir
    }

    pub fn engine(&self) -> PinyinEngine {
        create_pinyin_engine(self.write().path()).expect("engine must load")
    }
}

fn tokenizer_json(special_tokens: bool) -> String {
    let mut vocab: Vec<String> = (0..100)
        .map(|i| format!("\"{}\": {}", context_char(i), CONTEXT_FIRST_ID + i))
        .collect();
    vocab.push("\"行\": 120".to_string());
    vocab.push("\"长\": 121".to_string());
    vocab.push("\"[UNK]\": 4".to_string());
    if special_tokens {
        vocab.push("\"[CLS]\": 2".to_string());
        vocab.push("\"[SEP]\": 3".to_string());
    }
    format!(
        r###"{{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":null,"post_processor":null,"decoder":null,"model":{{"type":"WordPiece","unk_token":"[UNK]","continuing_subword_prefix":"##","max_input_chars_per_word":100,"vocab":{{{}}}}}}}"###,
        vocab.join(",")
    )
}

pub fn sentences(engine: &PinyinEngine, text: &str) -> Vec<String> {
    text_to_pinyin_phonemes(engine, text)
        .expect("phonemization must succeed")
        .sentences()
        .to_vec()
}

pub fn assert_read(cases: &[(&str, &str)]) {
    let engine = ModelDir::identity().engine();
    for (text, reading) in cases {
        assert_eq!(sentences(&engine, text), [*reading], "input {text:?}");
    }
}

pub fn described(engine: &PinyinEngine, text: &str) -> Vec<Vec<String>> {
    text_to_pinyin_tokens(engine, text)
        .expect("tokenization must succeed")
        .iter()
        .map(|sentence| {
            sentence
                .iter()
                .map(|token| match token {
                    PinyinToken::Syllable {
                        initial,
                        finale,
                        tone,
                    } => format!("S:{initial}|{finale}|{tone}"),
                    PinyinToken::Passthrough(s) => format!("P:{s}"),
                    _ => panic!("unknown token kind"),
                })
                .collect()
        })
        .collect()
}

pub fn create_error(dir: &TempDir) -> DengjenError {
    match create_pinyin_engine(dir.path()) {
        Ok(_) => panic!("engine creation must fail"),
        Err(error) => error,
    }
}
