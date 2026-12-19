use crate::common::{assert_pointed, engine, message, sentences};
use dengjen_hebrew_phonemizer::text_to_hebrew_phonemes;

#[test]
fn rule_212_unpointed_text_takes_the_model_points() {
    assert_eq!(sentences(&engine("patah"), "דג בת"), ["dagˈa vatˈa"]);
}

#[test]
fn rule_212_fully_pointed_text_does_not_run_the_model() {
    let broken = engine("rank_2");
    let text = "בַּת, שָׁלוֹם\nדָּג";
    assert_eq!(sentences(&broken, text), ["bˈat ʃˈalom dˈag"]);
}

#[test]
fn rule_212_empty_text_yields_no_sentence_without_a_model_error() {
    assert!(sentences(&engine("rank_2"), "").is_empty());
}

#[test]
fn rule_212_model_failure_on_unpointed_text_is_returned() {
    let result = text_to_hebrew_phonemes(&engine("rank_2"), "דג");
    let error = result.err().expect("must fail");
    assert!(message(error).starts_with("Nakdimon inference failed: expected a rank-3"));
}

#[test]
fn rule_212_pointed_word_does_not_stop_restoration_of_others() {
    let patah = engine("patah");
    assert_eq!(sentences(&patah, "בִּ דג"), ["bˈi dagˈa"]);
}

#[test]
fn rule_212_words_are_decided_one_by_one_across_all_whitespace() {
    let patah = engine("patah");
    assert_eq!(sentences(&patah, "דג בִ\nבת\tשוֹ"), ["dagˈa vˈi vatˈa ʃˈo"]);
}

#[test]
fn rule_212_partly_pointed_word_stays_as_written() {
    assert_eq!(sentences(&engine("patah"), "בַד דג"), ["vˈad dagˈa"]);
}

#[test]
fn rule_212_word_with_only_a_dagesh_takes_the_model_points() {
    assert_eq!(sentences(&engine("patah"), "דּג בת"), ["dagˈa vatˈa"]);
}

#[test]
fn rule_212_word_with_only_a_sin_dot_keeps_it_and_takes_the_model_vowels() {
    assert_eq!(sentences(&engine("patah"), "שׂם בת"), ["sˈam vatˈa"]);
}

#[test]
fn rule_212_written_dagesh_survives_restoration() {
    assert_eq!(sentences(&engine("patah"), "בּג בת"), ["bagˈa vatˈa"]);
}

#[test]
fn rule_212_word_with_only_a_rafe_takes_the_model_points() {
    assert_eq!(
        sentences(&engine("patah"), "ד\u{05BF}ג בת"),
        ["dagˈa vatˈa"]
    );
}

#[test]
fn rule_212_cantillation_alone_does_not_make_a_word_pointed() {
    assert_eq!(sentences(&engine("patah"), "ד\u{0591}ג"), ["dagˈa"]);
}

#[test]
fn rule_212_meteg_alone_does_not_make_a_word_pointed() {
    assert_eq!(sentences(&engine("patah"), "ד\u{05BD}ג"), ["dagˈa"]);
}

#[test]
fn rule_212_precomposed_letter_with_only_a_dot_takes_the_model_points() {
    assert_eq!(sentences(&engine("patah"), "\u{FB31}ג"), ["bagˈa"]);
}

#[test]
fn rule_212_precomposed_vowel_makes_a_word_pointed() {
    assert_pointed(&[("של\u{FB4B}ם", "ʃlˈom")]);
}

#[test]
fn rule_212_shuruk_alone_makes_a_word_pointed() {
    assert_pointed(&[("הוּ", "hˈu")]);
}

#[test]
fn rule_212_words_without_hebrew_letters_do_not_run_the_model() {
    assert_pointed(&[("בָ 12", "vˈa"), ("בָ hello , בָ", "vˈa vˈa")]);
}

#[test]
fn rule_212_maqaf_joins_one_word() {
    assert_eq!(sentences(&engine("patah"), "עַל\u{05BE}יד"), ["ʔˈaljd"]);
}

#[test]
fn rule_212_maqaf_and_sof_pasuq_do_not_point_a_word() {
    let patah = engine("patah");
    assert_eq!(sentences(&patah, "בִּ דג\u{05C3}"), ["bˈi dagˈa"]);
}

#[test]
fn rule_212_model_receives_the_whole_text() {
    let context = engine("context");
    assert_eq!(sentences(&context, "בָ? גד"), ["vˈa gidˈi"]);
}

#[test]
fn rule_212_partly_pointed_text_runs_the_model() {
    let result = text_to_hebrew_phonemes(&engine("rank_2"), "בַּ דג");
    assert!(result.is_err());
}
