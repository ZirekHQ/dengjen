#![cfg(feature = "japanese")]

use crate::phonemize_common::*;
use serde_json::{json, Value};

/// Loads a voice with `map`; an empty map accepts every phoneme.
fn voice(fixture: &str, map: Value) -> Model {
    assert!(
        std::env::var_os("DENGJEN_JA_DICT_DIR").is_some(),
        "set DENGJEN_JA_DICT_DIR to run japanese tests"
    );
    let dir = voice_dir(fixture);
    let config = json!({"phoneme_type": "openjtalk", "phoneme_id_map": map});
    load_in(dir.path(), config).expect("voice must load")
}

fn any_voice() -> Model {
    voice("synthetic_piper_batch.onnx", json!({}))
}

fn voice_with(symbols: &str) -> Model {
    let map: serde_json::Map<String, Value> = symbols
        .chars()
        .map(|c| (c.to_string(), json!([1])))
        .collect();
    voice("synthetic_piper_batch.onnx", Value::Object(map))
}

#[test]
fn rule028_signs_and_decimals_are_read_as_words() {
    assert_phonemes(
        &any_voice(),
        &[
            ("-12.5", &["^ma[inasujuuni][ite\u{e01b}g#o$"]),
            ("マイナス12.5", &["^ma[inasujuuni][ite\u{e01b}g#o$"]),
            ("+3.5", &["^pu[rasusa[\u{e01a}te\u{e01b}g#o$"]),
            (".5", &["^re][ete\u{e01b}g#o$"]),
            (".5%", &["^re][ete\u{e01b}go[paase]\u{e01a}to$"]),
            ("約．5", &["^ya][kure][ete\u{e01b}g#o$"]),
            ("012", &["^ze[roi]\u{e00e}ini][i$"]),
            ("気温-5", &["^ki[o\u{e019}mainasu]go$"]),
            (
                "気温は-12.5度",
                &["^ki[o\u{e01c}wama[inasujuuni][ite\u{e01b}go][do$"],
            ),
            ("5度から-3度", &["^go][dokarama[inasusa[\u{e01a}]do$"]),
            ("2、-3、", &["^n#i_ma[inasu]sa\u{e01c}$"]),
            ("3テスト-5", &["^sa[\u{e01a}tesUtomainasu]go$"]),
            (
                "クーポン-500円",
                &["^ku[upo\u{e019}ma]inasugo[\u{e012}aku]e\u{e01c}$"],
            ),
        ],
    );
}

#[test]
fn rule028_hyphens_that_are_not_minus_signs_are_not_read_as_minus() {
    assert_phonemes(
        &any_voice(),
        &[
            ("3時-5時", &["^sa[\u{e01c}]ji_go][ji$"]),
            ("三時－五時", &["^sa[\u{e01c}]ji_go][ji$"]),
            (
                "1時間-2時間",
                &["^i[\u{e00e}iji]ka\u{e01a}_ni[ji]ka\u{e01c}$"],
            ),
            ("10時半-11時", &["^ju[ujiha]\u{e01c}_ju[ui[\u{e00e}i]ji$"]),
            ("10代-20代", &["^ju[udai_ni[juu]dai$"]),
            (
                "10%-20%",
                &["^ju[\u{e005}paase]\u{e01a}to_ni[ju\u{e005}paase]\u{e01a}to$"],
            ),
            (
                "2026-12-07",
                &["^ni[ize]roni[iro]ku_i[\u{e00e}ini]i_ze[rona]na$"],
            ),
            ("A-1", &["^e][i_i[\u{e00e}i$"]),
            ("ＪＲ－１", &["^je[ia]aru_i[\u{e00e}i$"]),
            ("コロナ-19", &["^ko][rona_i[\u{e00e}I\u{e006}u]u$"]),
            ("アポロ-11号", &["^a][poro_i[\u{e00e}ii\u{e00e}i]goo$"]),
            (
                "(03)-1234",
                &["^ze[rosa]\u{e01c}_i[\u{e00e}ini]isa[\u{e01c}yo]\u{e01c}$"],
            ),
        ],
    );
}

#[test]
fn rule028_currency_symbols_are_read_after_the_amount() {
    assert_phonemes(
        &any_voice(),
        &[
            ("¥100", &["^\u{e012}a[ku]e\u{e01c}$"]),
            ("¥100円", &["^\u{e012}a[ku]e\u{e01c}$"]),
            ("￥1,200", &["^se][\u{e01a}ni[\u{e012}aku]e\u{e01c}$"]),
            ("¥100万", &["^\u{e012}a[kuma[\u{e01c}]e\u{e01c}$"]),
            (
                "¥1億5000万",
                &["^i[\u{e00e}i]okugo[se]\u{e019}ma[\u{e01c}]e\u{e01c}$"],
            ),
            ("-¥100", &["^ma[inasU\u{e012}a[ku]e\u{e01c}$"]),
            ("¥-100", &["^ma[inasU\u{e012}a[ku]e\u{e01c}$"]),
            ("-$5", &["^ma[inasugo][doru$"]),
            ("$12.5", &["^ju[uni][ite\u{e01b}go][doru$"]),
            ("$.50", &["^re][ete\u{e01b}go[oze[ro]doru$"]),
            ("$1,200", &["^se][\u{e01a}ni[\u{e012}aku]doru$"]),
            ("US$ 5", &["^yu[uesugo][doru$"]),
            ("€50", &["^go[juuyu]uro$"]),
            ("£20", &["^ni[ju\u{e005}po]\u{e01a}do$"]),
            ("₩100", &["^\u{e012}a[kuwo]\u{e01c}$"]),
            ("5€", &["^go[yu]uro$"]),
        ],
    );
}

#[test]
fn rule028_ranges_suffix_symbols_and_magnitudes_keep_the_old_readings() {
    assert_phonemes(
        &any_voice(),
        &[
            (
                "¥100-200",
                &["^i[\u{e00e}ize]roze][ro_ni[\u{e012}aku]e\u{e01c}$"],
            ),
            ("$5～10", &["^g#o_ju[u]doru$"]),
            ("5€ 10個", &["^go[yu]uro_ju][\u{e005}ko$"]),
            ("5€-10€", &["^go[yu]uro_i[\u{e00e}izeroyu]uro$"]),
            ("$100K", &["^\u{e012}a[kuke][i$"]),
            ("$5 million", &["^g#o_e[muaierueruaiooenu$"]),
            (
                "¥500 Tシャツ",
                &["^go[\u{e012}aku]e\u{e01a}_ti[i\u{e010}a\u{e00f}u$"],
            ),
            (
                "$25，3人分",
                &["^ni][juugo][doru_sa[\u{e01a}ni\u{e019}]bu\u{e01c}$"],
            ),
            (
                "$12,3456",
                &["^ju[uni][doru_sa[\u{e01c}ze]\u{e01c}yo][\u{e01c}\u{e012}akugo[juuro[ku$"],
            ),
        ],
    );
}

#[test]
fn rule028_a_dot_that_is_not_a_decimal_point_adds_no_zero() {
    assert_phonemes(
        &any_voice(),
        &[
            ("図.1", &["^z#u_i[\u{e00e}i$"]),
            ("打率.333", &["^da[ri\u{e00f}ure][ete\u{e01c}sa[\u{e01c}sa]\u{e01c}sa[\u{e01c}$"]),
            (
                "192.168.0.1",
                &["^\u{e012}a[ku\u{e006}u][ujuuni][ite\u{e01c}i[\u{e00e}iro]kUha[\u{e00e}i_re][ete\u{e01c}i[\u{e00e}i$"],
            ),
        ],
    );
}

#[test]
fn rule029_syllabic_n_takes_the_variant_of_the_next_consonant() {
    assert_phonemes(
        &any_voice(),
        &[
            ("さんぽ", &["^sa][\u{e019}po$"]),
            ("さんた", &["^sa][\u{e01a}ta$"]),
            ("さんか", &["^sa][\u{e01b}ka$"]),
            ("ほん", &["^ho][\u{e01c}$"]),
            ("ほんや", &["^ho][\u{e01c}ya$"]),
            ("ほん、ぽ", &["^ho][\u{e019}_p#o$"]),
        ],
    );
}

#[test]
fn rule030_pitch_marks_follow_the_dictionary_accent() {
    assert_phonemes(
        &any_voice(),
        &[
            ("こんにちは。", &["^ko[\u{e01a}ni\u{e00e}iwa$"]),
            ("雨", &["^a][me$"]),
            ("飴", &["^a[me$"]),
            ("箸です", &["^ha][\u{e010}idesU$"]),
            ("赤い花が咲く", &["^a[kaiha[na]gasa[ku$"]),
            ("はい、そうです", &["^ha][i_so[odesU$"]),
            ("きゃく", &["^\u{e006}a][ku$"]),
            ("がっこう", &["^ga[\u{e005}koo$"]),
        ],
    );
}

#[test]
fn rule030_the_end_marker_follows_the_trailing_punctuation() {
    let model = any_voice();
    for (marks, end) in [
        ("", "$"),
        ("。", "$"),
        ("！！", "$"),
        ("?", "?"),
        ("？", "?"),
        ("?!", "\u{e016}"),
        ("！？", "\u{e016}"),
        ("？！！", "\u{e016}"),
        ("？.", "\u{e017}"),
        ("。？", "\u{e017}"),
        ("？～", "\u{e018}"),
        ("〜？", "\u{e018}"),
    ] {
        let spoken = sentences(&model, &format!("行く{marks}"));
        assert_eq!(spoken, [format!("^i[ku{end}")], "marks {marks:?}");
    }
}

#[test]
fn rule030_prosody_rows_are_attached_for_a_voice_that_takes_prosody() {
    let model = voice("synthetic_piper_plus.onnx", json!({}));
    assert_phonemes(
        &model,
        &[
            (
                "こんにちは。",
                &["^ko[\u{e01a}ni\u{e00e}iwa$\t0,0,0;-4,1,5;-4,1,5;0,0,0;-3,2,4;-2,3,3;-2,3,3;-1,4,2;-1,4,2;0,5,1;0,5,1;0,0,0"],
            ),
            (
                "雨、飴?",
                &["^a][me_a[me?\t0,0,0;0,1,2;0,0,0;0,0,0;1,2,1;1,2,1;0,0,0;-1,1,2;0,0,0;0,2,1;0,2,1;0,0,0"],
            ),
        ],
    );
}

#[test]
fn rule113_accent_marks_the_voice_lacks_are_skipped() {
    assert_phonemes(&voice_with("^iku$"), &[("行く", &["^iku$"])]);
    assert_phonemes(&voice_with("^ha$i"), &[("はい", &["^hai$"])]);
}

#[test]
fn rule113_a_missing_symbol_without_substitute_is_an_error_naming_it() {
    let error = phonemize_error(&voice_with("^iu$["), "行く");
    assert_phonemization_error(&error, "no entry for phoneme `k` (U+006B)");
}

#[test]
fn rule113_missing_symbols_are_replaced_by_their_substitutes() {
    for (symbols, text, expected) in [
        ("^saNk$[]", "さんか", "^sa][Nka$"),
        ("^iku?[]", "行く?!", "^i[ku?"),
        ("^iku$[]", "行く?!", "^i[ku$"),
        ("^iku$[]", "行く?", "^i[ku$"),
        ("^ha\u{e010}idesu$[]", "箸です", "^ha][\u{e010}idesu$"),
    ] {
        assert_eq!(sentences(&voice_with(symbols), text), [expected], "{text}");
    }
}

#[test]
fn rule114_text_splits_at_newlines_and_sentence_marks() {
    assert_phonemes(
        &any_voice(),
        &[(
            "はい。本当？！そう？。\n行くよね？～うん",
            &[
                "^ha][i$",
                "^ho[\u{e01a}too\u{e016}",
                "^so[o\u{e017}",
                "^i[kuyone\u{e018}",
                "^u][\u{e01c}$",
            ],
        )],
    );
}

#[test]
fn rule114_control_characters_are_removed_and_latin_letters_are_spelled() {
    assert_phonemes(
        &any_voice(),
        &[("は\0い", &["^ha][i$"]), ("abc", &["^e[ebii\u{e010}ii$"])],
    );
}

#[test]
fn rule114_text_without_words_is_empty_output() {
    assert_phonemes(&any_voice(), &[("", &[]), ("  \n\t ", &[]), ("。！", &[])]);
}

#[test]
fn rule114_words_that_yield_no_phonemes_are_an_error() {
    let model = any_voice();
    for text in ["한", "ǂ"] {
        let error = phonemize_error(&model, text);
        assert_phonemization_error(&error, "OpenJTalk produced no phonemes");
    }
}

#[tracing_test::traced_test]
#[test]
fn rule114_one_silent_sentence_among_others_is_skipped_with_a_warning() {
    assert_phonemes(&any_voice(), &[("한。はい。", &["^ha][i$"])]);
    assert!(logs_contain(
        "skipping a sentence that produced no phonemes"
    ));
}
