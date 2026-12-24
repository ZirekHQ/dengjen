//! Japanese reading with the real dictionary. A missing dictionary fails.

#![cfg(feature = "japanese")]

use crate::audio::real_voice_config;
use crate::common::{Model, Voice};
use crate::phonemize_common::sentences;
use std::collections::HashSet;

type Cases = &'static [(&'static str, &'static [&'static str])];

const MISAKI: Cases = &[
    ("今日は日本に行きます。", &["kʲoːwa niʔpoɴni ikimasu."]),
    ("日本一になる。", &["niʔpoɴitɕini naru."]),
    ("明日は雨です。", &["aɕitawa amedesu."]),
    ("ありがとうございます。", &["ariɡatoː ɡozaimasu."]),
    ("東京で5時に会います。", &["toːkʲoːde ɡodʑini aimasu."]),
    (
        "2025年10月7日です。",
        &["niseɴ nidʑuː ɡoneɴ dʑuːɡatsu nanokadesu."],
    ),
    ("コーヒーをください。", &["koːhiːo kudasai."]),
    ("ちょっと待って。", &["tɕoʔto maʔte."]),
    ("はい、わかりました！", &["hai, wakarimaɕita!"]),
];

const SPACING: Cases = &[
    ("私は猫が好きです", &["wataɕiwa nekoɡa sukidesu"]),
    ("食べます", &["tabemasu"]),
    ("そうなんです", &["soːnaɴdesu"]),
    ("はい\u{3000}いいえ", &["hai iːe"]),
];

const SYLLABIC_N: Cases = &[
    ("本ん", &["hoɴɴ"]),
    ("ん", &["ɴ"]),
    ("ンジャメナ", &["ɴdʑamena"]),
    ("はい ンジャメナ", &["hai ɴdʑamena"]),
];

const LONG_VOWELS: Cases = &[
    ("あー", &["aː"]),
    ("えー、おー", &["eː, oː"]),
    ("お母さん", &["okaːsaɴ"]),
    ("ウィンドウ", &["wiɴdoː"]),
    ("ー", &["ː"]),
];

const SMALL_KANA: Cases = &[
    ("ファイル", &["fairu"]),
    ("ティッシュ", &["tiʔɕu"]),
    ("ヴァイオリン", &["baioriɴ"]),
    ("チェック", &["tɕeʔku"]),
    ("キェ", &["kʲe"]),
    ("クァ", &["kua"]),
    ("グァ", &["ɡua"]),
    ("クヮ", &["kuwa"]),
    ("フュージョン", &["fujuːdʑoɴ"]),
];

const REPLACED_SYMBOLS: Cases = &[
    ("ゆず", &["juzu"]),
    ("グヮ", &["ɡʷa"]),
    ("じゃあ", &["dʑaː"]),
    ("つき", &["tsuki"]),
    ("ちゃ", &["tɕa"]),
    ("テュ", &["tʲu"]),
    ("びゃく", &["bʲaku"]),
    ("デュエット", &["dʲueʔto"]),
    ("ぎゃく", &["ɡʲaku"]),
    ("きゃく", &["kʲaku"]),
    ("みゃく", &["mʲaku"]),
    ("ぴゃ", &["pʲa"]),
    ("りゃく", &["rʲaku"]),
    ("にゃ", &["ɲa"]),
    ("ひゃく", &["çaku"]),
    ("しゃしん", &["ɕaɕiɴ"]),
];

const PUNCTUATION: Cases = &[
    ("あ、い", &["a, i"]),
    ("あ，い", &["a, i"]),
    ("あ,い", &["a, i"]),
    ("あ．", &["a."]),
    ("あ。", &["a."]),
    ("あ.い", &["a. i"]),
    ("あ！", &["a!"]),
    ("あ!", &["a!"]),
    ("あ？", &["a?"]),
    ("あ?", &["a?"]),
    ("あ：い", &["a: i"]),
    ("あ:い", &["a: i"]),
    ("あ；い", &["a; i"]),
    ("あ;い", &["a; i"]),
    ("あ…い", &["a…i"]),
    ("あ—い", &["a—i"]),
];

const BRACKETS: Cases = &[
    ("「あ」", &["“a”"]),
    ("あ「い」う", &["a “i” u"]),
    ("あ『い』", &["a “i”"]),
    ("あ【い】", &["a “i”"]),
    ("あ〈い〉", &["a “i”"]),
    ("あ《い》", &["a “i”"]),
    ("あ«い»", &["a “i”"]),
    ("あ“い”う", &["a “i” u"]),
    ("あ（い）う", &["a (i) u"]),
    ("あ(い)う", &["a (i) u"]),
    ("「」", &["“”"]),
];

// An ASCII quote is read as a closing quote on both sides.
const ASCII_QUOTES: Cases = &[("あ\"い\"う", &["a” i” u"])];

const DROPPED: Cases = &[
    ("あ・い", &["a i"]),
    ("ジョン・スミス", &["dʑoɴ sumisu"]),
    ("はい♪いいえ", &["hai iːe"]),
    ("はい〜", &["hai"]),
    ("・", &[]),
    ("♪", &[]),
    ("🙂", &[]),
];

const LATIN: Cases = &[
    ("ABC", &["eibiːɕiː"]),
    ("ABCはい", &["eibiːɕiːhai"]),
    ("hello world。", &["eitɕiiːerueruoː waːrudo."]),
];

// The minus sign is not read.
const DIGITS: Cases = &[
    ("5", &["ɡo"]),
    ("0", &["zero"]),
    ("-3", &["saɴ"]),
    ("007", &["zerozero nana"]),
    ("0.5", &["reːteɴ ɡo"]),
    ("3.14", &["saɴteɴ itɕijoɴ"]),
    ("100円", &["çakueɴ"]),
    ("50%", &["ɡodʑuʔpaːseɴto"]),
];

const SENTENCES: Cases = &[
    (
        "はい。いいえ！そう？うん!ほら?ね\nよ",
        &["hai.", "iːe!", "soː?", "uɴ!", "hora?", "ne", "jo"],
    ),
    ("はい.いいえ", &["hai. iːe"]),
    ("！？", &["!", "?"]),
];

const BLANK_AND_PUNCTUATION: Cases = &[
    ("", &[]),
    (" \n ", &[]),
    ("\u{3000}", &[]),
    ("。", &["."]),
    ("、", &[","]),
    ("…", &["…"]),
];

const ALL: &[Cases] = &[
    MISAKI,
    SPACING,
    SYLLABIC_N,
    LONG_VOWELS,
    SMALL_KANA,
    REPLACED_SYMBOLS,
    PUNCTUATION,
    BRACKETS,
    ASCII_QUOTES,
    DROPPED,
    LATIN,
    DIGITS,
    SENTENCES,
    BLANK_AND_PUNCTUATION,
];

fn voice() -> Model {
    assert!(
        std::env::var_os("DENGJEN_JA_DICT_DIR").is_some(),
        "set DENGJEN_JA_DICT_DIR to run japanese tests"
    );
    Voice::new("echo", &["jf_a"]).load()
}

fn assert_reads(cases: Cases) {
    let model = voice();
    let mismatches: Vec<String> = cases
        .iter()
        .map(|(text, expected)| (text, expected, sentences(&model, text)))
        .filter(|(_, expected, actual)| actual != *expected)
        .map(|(text, expected, actual)| format!("{text:?}: {expected:?} != {actual:?}"))
        .collect();
    assert!(mismatches.is_empty(), "{mismatches:#?}");
}

macro_rules! reads {
    ($name:ident, $cases:expr) => {
        #[test]
        fn $name() {
            assert_reads($cases);
        }
    };
}

reads!(rule020_the_misaki_sentences, MISAKI);
reads!(rule020_words_are_spaced_unless_chained, SPACING);
reads!(rule020_a_word_starting_with_n_attaches, SYLLABIC_N);
reads!(rule020_long_vowels_use_the_length_mark, LONG_VOWELS);
reads!(rule020_small_kana, SMALL_KANA);
reads!(
    rule020_symbols_are_fitted_to_the_vocabulary,
    REPLACED_SYMBOLS
);
reads!(rule020_punctuation_maps_to_ascii, PUNCTUATION);
reads!(rule020_brackets_become_curly_quotes, BRACKETS);
reads!(rule020_ascii_quotes_close_on_both_sides, ASCII_QUOTES);
reads!(rule020_unpronounced_symbols_are_dropped, DROPPED);
reads!(rule020_latin_words_are_spelled_letter_by_letter, LATIN);
reads!(rule020_digits_are_read_as_words, DIGITS);
reads!(rule020_sentences_split_at_terminators, SENTENCES);
reads!(rule020_blank_and_punctuation_only, BLANK_AND_PUNCTUATION);

fn every_output() -> String {
    let model = voice();
    ALL.iter()
        .flat_map(|cases| cases.iter())
        .flat_map(|(text, _)| sentences(&model, text))
        .collect()
}

fn model_vocabulary() -> Option<HashSet<char>> {
    let path = real_voice_config()?.with_file_name("tokenizer.json");
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let vocab = json["model"]["vocab"].as_object().expect("model.vocab");
    Some(vocab.keys().flat_map(|key| key.chars()).collect())
}

#[test]
fn rule020_no_misaki_only_symbol_is_output() {
    let output = every_output();
    let raw: Vec<char> = "gGKᵝʥʦʨƫᶀᶁᶃᶄᶆᶈᶉ"
        .chars()
        .filter(|c| output.contains(*c))
        .collect();
    assert!(raw.is_empty(), "{raw:?}");
}

// `ʑ` (from じ) and `ʷ` (from グヮ) are not in the vocabulary, so synthesis drops them.
#[test]
fn rule020_only_two_output_symbols_are_missing_from_the_model_vocabulary() {
    let Some(vocabulary) = model_vocabulary() else {
        return;
    };
    let unknown: HashSet<char> = every_output()
        .chars()
        .filter(|c| !vocabulary.contains(c))
        .collect();
    assert_eq!(unknown, HashSet::from(['ʑ', 'ʷ']));
}
