use crate::common::*;
use dengjen_pinyin_phonemizer::{create_pinyin_engine, text_to_pinyin_tokens};
use dengjen_tts_core::DengjenError;

fn syllables() -> ModelDir {
    let mut dir = ModelDir::polyphonic("prefers_low_candidate");
    dir.monophonic =
        "中\tㄓㄨㄥ1\n爱\tㄞ4\n好\tㄏㄠ3\n呢\tㄋㄜ0\n嗯\tㄣ2\n女\tㄋㄩ3\n啊\tㄚ\n呀\tXX5\n哦\n"
            .to_string();
    dir.char_bopomofo = r#"{"好": ["ㄏㄠ4"], "走": ["ㄗㄡ3", "ㄘㄡ4"], "空": []}"#.to_string();
    dir.bopomofo_to_pinyin = r#"{"ㄓㄨㄥ":"zhong","ㄞ":"ai","ㄏㄠ":"hao","ㄋㄜ":"ne","ㄣ":"EN","ㄋㄩ":"nv","ㄗㄡ":"zou","ㄘㄡ":"cou"}"#.to_string();
    dir
}

#[test]
fn rule011_syllables_split_into_initial_final_and_tone() {
    let engine = syllables().engine();
    assert_eq!(
        described(&engine, "中爱女"),
        [["S:zh|ong|1", "S:|ai|4", "S:n|v|3"]]
    );
}

#[test]
fn rule011_zero_initial_is_written_as_o_slash_in_phonemes() {
    let engine = syllables().engine();
    assert_eq!(sentences(&engine, "中爱"), ["zhong1Øai4"]);
}

#[test]
fn rule011_tone_zero_and_non_pinyin_strings_pass_through() {
    let engine = syllables().engine();
    assert_eq!(described(&engine, "呢嗯"), [["P:ne0", "P:EN2"]]);
}

#[test]
fn rule009_unconvertible_bopomofo_passes_through_raw() {
    let engine = syllables().engine();
    assert_eq!(described(&engine, "啊呀"), [["P:ㄚ", "P:XX5"]]);
}

#[test]
fn rule202_dictionary_line_without_tab_gives_an_empty_token() {
    let engine = syllables().engine();
    assert_eq!(described(&engine, "哦"), [["P:"]]);
}

#[test]
fn rule009_single_reading_table_wins_over_first_listed_reading() {
    let engine = syllables().engine();
    assert_eq!(described(&engine, "好走"), [["S:h|ao|3", "S:z|ou|3"]]);
}

#[test]
fn rule009_model_picks_the_reading_of_a_polyphonic_character() {
    let low = ModelDir::polyphonic("prefers_low_candidate").engine();
    let high = ModelDir::polyphonic("prefers_high_candidate").engine();
    assert_eq!(sentences(&low, "行"), [label(3)]);
    assert_eq!(sentences(&high, "行"), [label(7)]);
}

#[test]
fn rule009_model_wins_over_single_reading_table() {
    let mut dir = ModelDir::polyphonic("prefers_low_candidate");
    dir.monophonic = "行\tmono\n".to_string();
    assert_eq!(sentences(&dir.engine(), "行"), [label(3)]);
}

#[test]
fn rule145_winner_is_taken_over_all_labels_not_only_candidates() {
    let engine = ModelDir::polyphonic("ignores_mask").engine();
    assert_eq!(sentences(&engine, "行"), [label(0)]);
}

fn window_reading(model: &'static str, length: usize, target: usize) -> String {
    let engine = ModelDir::polyphonic(model).engine();
    let text: String = (0..length)
        .map(|i| if i == target { '行' } else { context_char(i) })
        .collect();
    let joined = sentences(&engine, &text).concat();
    let start = joined.find('<').expect("model label in output");
    joined[start..start + 5].to_string()
}

#[test]
fn rule067_window_uses_characters_34_to_65_around_position_50() {
    assert_eq!(window_reading("sequence_length", 100, 50), label(34));
    assert_eq!(
        window_reading("first_token_id", 100, 50),
        label(CONTEXT_FIRST_ID + 34)
    );
    assert_eq!(
        window_reading("last_token_id", 100, 50),
        label(CONTEXT_FIRST_ID + 65)
    );
    assert_eq!(window_reading("position_id", 100, 50), label(17));
    assert_eq!(window_reading("token_id_at_position", 100, 50), label(120));
}

#[test]
fn rule067_window_is_clamped_at_the_start() {
    assert_eq!(window_reading("sequence_length", 100, 1), label(19));
    assert_eq!(window_reading("position_id", 100, 1), label(2));
    assert_eq!(
        window_reading("first_token_id", 100, 1),
        label(CONTEXT_FIRST_ID)
    );
}

#[test]
fn rule067_window_is_clamped_at_the_end() {
    assert_eq!(window_reading("sequence_length", 100, 99), label(19));
    assert_eq!(window_reading("position_id", 100, 99), label(17));
    assert_eq!(
        window_reading("first_token_id", 100, 99),
        label(CONTEXT_FIRST_ID + 83)
    );
}

#[test]
fn rule067_window_does_not_cross_a_sentence_end() {
    let engine = ModelDir::polyphonic("sequence_length").engine();
    let text = format!("{}。行", context_char(0));
    assert_eq!(sentences(&engine, &text), [".。".to_string(), label(3)]);
}

#[test]
fn rule067_cls_and_sep_ids_come_from_the_tokenizer() {
    assert_eq!(window_reading("first_id", 1, 0), label(2));
    assert_eq!(window_reading("last_id", 1, 0), label(3));
}

#[test]
fn rule067_cls_and_sep_fall_back_to_101_and_102() {
    for (model, expected) in [("first_id", 101), ("last_id", 102)] {
        let mut dir = ModelDir::polyphonic(model);
        dir.special_tokens = false;
        assert_eq!(sentences(&dir.engine(), "行"), [label(expected)]);
    }
}

#[test]
fn rule067_unknown_token_uses_the_tokenizer_unk_id() {
    let mut dir = ModelDir::polyphonic("first_token_id");
    dir.monophonic = "中\t.\n".to_string();
    assert_eq!(
        sentences(&dir.engine(), "中行"),
        [".".to_string() + &label(4)]
    );
}

#[test]
fn rule067_attention_is_all_ones_and_token_types_all_zeros() {
    assert_eq!(
        window_reading("attention_plus_type_sum", 100, 50),
        label(34)
    );
}

#[test]
fn rule145_char_id_is_the_index_in_the_sorted_polyphonic_list() {
    let engine = ModelDir::polyphonic("char_id").engine();
    assert_eq!(sentences(&engine, "行长"), [label(0) + &label(1)]);
}

#[test]
fn rule145_char_id_does_not_depend_on_the_file_order() {
    let mut dir = ModelDir::polyphonic("char_id");
    let (first, rest): (Vec<&str>, Vec<&str>) = dir
        .polyphonic
        .lines()
        .partition(|line| line.starts_with('长'));
    dir.polyphonic = [first, rest].concat().join("\n");
    assert_eq!(sentences(&dir.engine(), "行长"), [label(0) + &label(1)]);
}

#[test]
fn rule202_malformed_json_table_is_an_error_that_names_the_file() {
    for file in [
        "char_bopomofo_dict.json",
        "bopomofo_to_pinyin_wo_tune_dict.json",
    ] {
        let dir = ModelDir::identity().write();
        std::fs::write(dir.path().join(file), "{").expect("write");
        match create_error(&dir) {
            DengjenError::PhonemizationError(message) => {
                assert!(message.contains(file), "{file}: {message}")
            }
            other => panic!("{file}: unexpected error {other:?}"),
        }
    }
}

#[test]
fn rule145_wrong_output_shape_is_an_inference_error() {
    for (model, expected) in [
        ("width_too_small", "output width 127"),
        ("width_too_large", "output width 129"),
        ("batch_two", "expected batch size 1"),
        ("rank_one", "expected a rank-2"),
    ] {
        let engine = ModelDir::polyphonic(model).engine();
        match text_to_pinyin_tokens(&engine, "行") {
            Err(DengjenError::InferenceError(message)) => {
                assert!(message.contains(expected), "{model}: {message}")
            }
            Err(other) => panic!("{model}: unexpected error {other:?}"),
            Ok(_) => panic!("{model}: must fail"),
        }
    }
}

#[test]
fn rule202_each_missing_file_fails_creation_with_its_error_kind() {
    for (file, inference) in [
        ("MONOPHONIC_CHARS.txt", false),
        ("POLYPHONIC_CHARS.txt", false),
        ("char_bopomofo_dict.json", false),
        ("bopomofo_to_pinyin_wo_tune_dict.json", false),
        ("g2pw.onnx", true),
        ("tokenizer.json", true),
    ] {
        let dir = ModelDir::identity().write();
        std::fs::remove_file(dir.path().join(file)).expect("remove");
        match create_error(&dir) {
            DengjenError::InferenceError(_) if inference => {}
            DengjenError::PhonemizationError(_) if !inference => {}
            other => panic!("{file}: unexpected error {other:?}"),
        }
    }
}

#[test]
fn rule202_line_with_no_character_is_rejected_and_blank_lines_are_skipped() {
    let mut bad = ModelDir::identity();
    bad.monophonic = "\tx\n".to_string();
    let error = create_error(&bad.write()).to_string();
    assert!(error.contains("Malformed line"), "{error}");

    let mut blank = ModelDir::identity();
    blank.monophonic = "\n好\t好\n  \n".to_string();
    let dir = blank.write();
    let engine = create_pinyin_engine(dir.path()).expect("engine must load");
    assert_eq!(sentences(&engine, "好"), ["好"]);
}

#[test]
fn rule247_quotes_are_removed_and_chinese_terminators_split_sentences() {
    let engine = ModelDir::identity().engine();
    assert_eq!(
        sentences(&engine, "他说“好”。走吧！\"好\"？走"),
        ["他说好。", "走吧！", "好？", "走"]
    );
    assert_eq!(sentences(&engine, "好！？"), ["好！", "？"]);
    assert_eq!(sentences(&engine, "好.走;好"), ["好.走;好"]);
    assert_eq!(sentences(&engine, ""), Vec::<String>::new());
}

#[test]
fn rule009_listed_punctuation_and_space_are_kept() {
    let engine = ModelDir::identity().engine();
    assert_eq!(
        sentences(&engine, "好.?—…、，,：:；; 好"),
        ["好.?", "—…、，,：:；; 好"]
    );
}

#[test]
fn rule009_unlisted_punctuation_symbols_and_line_breaks_are_dropped() {
    assert_read(&[("（好）《走》·\n\t~#@*好😀", "好走好")]);
}

#[test]
fn rule070_numbers_are_normalized_before_reading() {
    assert_read(&[
        ("2024年", "二零二四年"),
        ("-7℃", "零下七度"),
        ("-12.5%", "负百分之十二点五"),
        ("1，000", "一，零零零"),
    ]);
}

#[test]
fn rule070_malformed_comma_grouping_keeps_the_comma() {
    assert_read(&[
        ("1,00", "一,零零"),
        ("1,0000", "一,零零零零"),
        ("1000,000", "一千,零零零"),
        ("1, 000", "一, 零零零"),
    ]);
}

#[test]
fn rule070_hyphen_chains_have_no_range_word() {
    assert_read(&[
        ("2024-12-18", "二千零二十四十二十八"),
        ("010-1234-5678", "零一零一千二百三十四五千六百七十八"),
    ]);
}

#[test]
fn rule009_real_model_reads_ni_hao() {
    let Ok(model_dir) = std::env::var("DENGJEN_PINYIN_TEST_MODEL_DIR") else {
        eprintln!("skipping: DENGJEN_PINYIN_TEST_MODEL_DIR not set");
        return;
    };
    let engine = create_pinyin_engine(std::path::Path::new(&model_dir))
        .expect("configured model directory must load");
    assert_eq!(sentences(&engine, "你好"), ["ni3hao3"]);
}
