use crate::common::*;
use dengjen_pinyin_phonemizer::{
    normalize_numbers, text_to_pinyin_phonemes, text_to_pinyin_tokens,
};
use dengjen_tts_core::DengjenError;

#[test]
fn decided_rule099_currency_follows_the_magnitude() {
    for (text, reading) in [
        ("$5万", "五万美元"),
        ("$3.5亿", "三点五亿美元"),
        ("￥1.5万", "一点五万元"),
        ("$5千万", "五千万美元"),
        ("$5-10万", "五到十万美元"),
    ] {
        assert_eq!(normalize_numbers(text), reading, "input {text:?}");
    }
}

#[test]
fn decided_rule099_written_currency_word_is_not_doubled() {
    for (text, reading) in [
        ("¥5元", "五元"),
        ("$5美元", "五美元"),
        ("$5万美元", "五万美元"),
        ("$5-10美元", "五到十美元"),
    ] {
        assert_eq!(normalize_numbers(text), reading, "input {text:?}");
    }
}

#[test]
fn decided_rule099_currency_word_is_dropped_only_where_the_reading_ends_with_it() {
    for (text, reading) in [
        ("$1-2-3美元", "一美元-二-三美元"),
        ("¥1-2-3元", "一元-二-三元"),
        ("$5-¥3美元", "五美元到三元美元"),
        ("¥1-$2元", "一元到二美元元"),
        ("$5 美元", "五 美元"),
    ] {
        assert_eq!(normalize_numbers(text), reading, "input {text:?}");
    }
}

#[test]
fn decided_rule099_every_unreadable_currency_sign_is_an_error() {
    let engine = ModelDir::identity().engine();
    for text in ["﷼5", "﹩5", "֏5", "؋5", "৳5", "૱5", "௹5", "៛5", "꠸5"] {
        assert!(
            text_to_pinyin_phonemes(&engine, text).is_err(),
            "input {text:?}"
        );
    }
}

#[test]
fn decided_rule099_other_currency_signs_are_errors() {
    let engine = ModelDir::identity().engine();
    for text in ["₿5", "￦5", "₮5", "￡5"] {
        assert!(
            text_to_pinyin_phonemes(&engine, text).is_err(),
            "input {text:?}"
        );
    }
}

#[test]
fn decided_rule099_minus_sign_is_read_as_fu() {
    assert_read(&[
        ("-5", "负五"),
        ("\u{2212}5", "负五"),
        ("-3.5", "负三点五"),
        ("气温-5", "气温负五"),
    ]);
}

#[test]
fn decided_rule099_currency_signs_are_read_after_the_amount() {
    assert_read(&[
        ("¥5", "五元"),
        ("￥5", "五元"),
        ("$5", "五美元"),
        ("€5", "五欧元"),
        ("£5", "五英镑"),
        ("价$3.5。", "价三点五美元。"),
        ("-$5", "负五美元"),
    ]);
}

#[test]
fn decided_rule099_unreadable_letters_are_a_phonemization_error() {
    let engine = ModelDir::identity().engine();
    for text in ["用AI。", "hello", "好。OK", "Ａ", "α", "д", "龘", "7°F"] {
        assert!(
            matches!(
                text_to_pinyin_tokens(&engine, text),
                Err(DengjenError::PhonemizationError(_))
            ),
            "tokens for {text:?} must fail"
        );
        assert!(
            matches!(
                text_to_pinyin_phonemes(&engine, text),
                Err(DengjenError::PhonemizationError(_))
            ),
            "phonemes for {text:?} must fail"
        );
    }
}

#[test]
fn decided_rule069_percent_range_reads_dao_without_a_negative() {
    assert_read(&[
        ("10-20%", "百分之十到百分之二十"),
        ("10%-20%", "百分之十到百分之二十"),
        ("1.5-2.5%", "百分之一点五到百分之二点五"),
        ("10-20％", "百分之十到百分之二十"),
    ]);
}

#[test]
fn decided_rule068_celsius_range_reads_dao_with_one_unit() {
    assert_read(&[
        ("5-10℃", "五到十度"),
        ("5-10°C", "五到十度"),
        ("-5-10℃", "零下五到十度"),
        ("-10--5℃", "零下十到零下五度"),
    ]);
}

#[test]
fn decided_rule070_plain_range_reads_dao() {
    assert_read(&[("5-10", "五到十"), ("从5-10个", "从五到十个")]);
}

#[test]
fn decided_rule247_ascii_exclamation_and_question_end_a_sentence() {
    let engine = ModelDir::identity().engine();
    assert_eq!(sentences(&engine, "好!走?好"), ["好!", "走?", "好"]);
    assert_eq!(sentences(&engine, "好?!"), ["好?", "!"]);
}

#[test]
fn decided_rule070_comma_groups_of_three_are_one_number() {
    assert_read(&[
        ("1,000", "一千"),
        ("1,234,567", "一百二十三万四千五百六十七"),
        ("1,000.5", "一千点五"),
        ("1,000%", "百分之一千"),
        ("100,000,000", "一零零零零零零零零"),
    ]);
}

#[test]
fn decided_rule070_full_width_digits_read_like_ascii_digits() {
    assert_read(&[
        ("１２３", "一百二十三"),
        ("２０２４年", "二零二四年"),
        ("００７", "零零七"),
        ("３.５", "三点五"),
        ("５０％", "百分之五十"),
        ("７℃", "七度"),
    ]);
}
