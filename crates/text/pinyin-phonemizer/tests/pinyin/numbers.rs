use dengjen_pinyin_phonemizer::normalize_numbers;

fn assert_normalized(cases: &[(&str, &str)]) {
    for (input, expected) in cases {
        assert_eq!(normalize_numbers(input), *expected, "input {input:?}");
    }
}

#[test]
fn a_hyphen_straight_after_a_word_joins_a_name() {
    assert_normalized(&[
        ("歼-20", "歼-二十"),
        ("东风-41好", "东风-四十一好"),
        ("F-16", "F-十六"),
        ("歼\u{2212}20", "歼\u{2212}二十"),
        ("歼－20", "歼-二十"),
    ]);
}

#[test]
fn a_hyphen_after_a_value_word_unit_or_currency_is_a_minus() {
    assert_normalized(&[
        ("气温-5", "气温负五"),
        ("温度-5", "温度负五"),
        ("结果为-5", "结果为负五"),
        ("他是-5", "他是负五"),
        ("降到-5", "降到负五"),
        ("降至-5", "降至负五"),
        ("约-5", "约负五"),
        ("从-5到5", "从负五到五"),
        ("室外-5℃", "室外零下五度"),
        ("下跌-5%", "下跌负百分之五"),
        ("亏损-$5", "亏损负五美元"),
        ("他说，-5", "他说，负五"),
        ("好 -5", "好 负五"),
    ]);
}

#[test]
fn both_ends_of_a_range_share_the_unit_and_the_wording() {
    assert_normalized(&[
        ("-5℃--1", "零下五度到零下一"),
        ("10%-20", "百分之十到百分之二十"),
        ("2024-2025年", "二零二四到二零二五年"),
        ("5-2025年", "五到二零二五年"),
    ]);
}

#[test]
fn a_name_made_of_two_numbers_has_no_range_word() {
    assert_normalized(&[
        ("波音-737-800", "波音-七百三十七-八百"),
        ("歼-10-20", "歼-十-二十"),
    ]);
}

#[test]
fn a_unit_word_or_magnitude_makes_the_hyphen_a_minus() {
    assert_normalized(&[
        ("室外-5度", "室外负五度"),
        ("利润-5元", "利润负五元"),
        ("亏损-3万", "亏损负三万"),
        ("降到了-5", "降到了负五"),
        ("零下-5", "零下负五"),
    ]);
}

#[test]
fn a_percent_sign_is_not_shared_with_an_end_that_cannot_be_a_percentage() {
    assert_normalized(&[
        ("利率5%-10年期", "利率百分之五到十年期"),
        ("10%-$5", "百分之十到五美元"),
        ("5%-10€", "百分之五到十欧元"),
        ("5%-10$", "百分之五到十美元"),
        ("5%-10", "百分之五到百分之十"),
    ]);
}

#[test]
fn two_numbers_with_the_same_word_are_a_range() {
    assert_normalized(&[
        ("100元-200元", "一百元到二百元"),
        ("20度-30度", "二十度到三十度"),
        ("3亿元-5亿元", "三亿元到五亿元"),
        ("2万人-3万人", "二万人到三万人"),
        ("5千米-10千米", "五千米到十千米"),
        ("2024年-2025年", "二零二四年到二零二五年"),
    ]);
}

#[test]
fn a_minus_before_a_written_unit_or_after_a_loss_is_kept() {
    assert_normalized(&[
        ("利润-5美元", "利润负五美元"),
        ("利润-5欧元", "利润负五欧元"),
        ("利润-5英镑", "利润负五英镑"),
        ("室外-5摄氏度", "室外负五摄氏度"),
        ("亏损-5", "亏损负五"),
    ]);
}

#[test]
fn an_area_code_starts_a_number_that_reads_digit_by_digit() {
    assert_normalized(&[
        ("联系电话010-62781234", "联系电话零一零-六二七八一二三四"),
        ("0755-8321", "零七五五-八三二一"),
    ]);
}

#[test]
fn a_written_unit_after_the_chain_makes_it_no_phone_number() {
    assert_normalized(&[
        ("010-100元", "零一零到一百元"),
        ("010-100€", "零一零到一百欧元"),
        ("010-100€-200€", "零一零到一百欧元到二百欧元"),
    ]);
}

#[test]
fn a_name_that_ends_like_a_value_word_keeps_its_hyphen() {
    assert_normalized(&[("华为-5", "华为-五"), ("华为-5元", "华为负五元")]);
}

#[test]
fn a_currency_sign_and_a_percent_sign_stay_on_their_own_end() {
    assert_normalized(&[
        ("$5-10%", "五美元到百分之十"),
        ("$100-20%", "一百美元到百分之二十"),
        ("5%-10元", "百分之五到十元"),
        ("$2024-2025年", "二千零二十四美元到二零二五年"),
        ("10%-2万", "百分之十到二万"),
        ("5万-10%", "五万到百分之十"),
    ]);
}

#[test]
fn a_currency_sign_after_the_number_is_a_written_unit() {
    assert_normalized(&[
        ("利润-5€", "利润负五欧元"),
        ("利润-5$", "利润负五美元"),
        ("5€-10€", "五欧元到十欧元"),
        ("5€-€10", "五欧元到十欧元"),
        ("5¥-￥10", "五元到十元"),
        ("利润-5€-10€", "利润负五欧元到十欧元"),
    ]);
}

#[test]
fn the_currency_sign_of_the_next_amount_is_no_unit_of_the_name() {
    assert_normalized(&[
        ("iPhone-15 ¥5999", "iPhone-十五 五千九百九十九元"),
        ("B-52 $100", "B-五十二 一百美元"),
        ("B-52 $-100", "B-五十二 负一百美元"),
        ("歼-20 €5", "歼-二十 五欧元"),
    ]);
}

#[test]
fn a_word_that_starts_with_yuan_is_not_the_written_currency() {
    assert_normalized(&[
        ("¥100元旦", "一百元元旦"),
        ("¥100元宵", "一百元元宵"),
        ("¥100元件", "一百元元件"),
        ("¥100元", "一百元"),
        ("5%-10元旦特惠", "百分之五到百分之十元旦特惠"),
        ("歼-20元旦亮相", "歼-二十元旦亮相"),
    ]);
}

#[test]
fn a_comma_grouped_number_is_not_a_year() {
    assert_normalized(&[("1,000-2000年", "一千到二零零零年")]);
}

#[test]
fn rule010_integers_use_place_units_and_single_zero_for_gaps() {
    assert_normalized(&[
        ("0", "零"),
        ("3", "三"),
        ("10", "十"),
        ("11", "十一"),
        ("20", "二十"),
        ("100", "一百"),
        ("101", "一百零一"),
        ("110", "一百一十"),
        ("1001", "一千零一"),
        ("1010", "一千零一十"),
        ("2500", "二千五百"),
        ("10000", "一万"),
        ("10005", "一万零五"),
        ("10050", "一万零五十"),
        ("10100", "一万零一百"),
        ("10999", "一万零九百九十九"),
        ("11000", "一万一千"),
        ("100000", "十万"),
        ("123456", "十二万三千四百五十六"),
        ("10000000", "一千万"),
        ("99999999", "九千九百九十九万九千九百九十九"),
    ]);
}

#[test]
fn rule238_leading_zero_or_more_than_eight_digits_reads_digit_by_digit() {
    assert_normalized(&[
        ("007", "零零七"),
        ("05", "零五"),
        ("00", "零零"),
        ("100000000", "一零零零零零零零零"),
        ("13800138000", "一三八零零一三八零零零"),
        (
            "18446744073709551616",
            "一八四四六七四四零七三七零九五五一六一六",
        ),
    ]);
}

#[test]
fn rule070_four_digits_before_nian_read_as_a_year() {
    assert_normalized(&[
        ("2024年", "二零二四年"),
        ("1000年", "一零零零年"),
        ("10年", "十年"),
        ("999年", "九百九十九年"),
        ("12345年", "一万二千三百四十五年"),
        ("2024 年", "二千零二十四 年"),
    ]);
}

#[test]
fn rule070_decimals_use_dian_and_single_digits() {
    assert_normalized(&[
        ("3.14", "三点一四"),
        ("3.05", "三点零五"),
        ("0.5", "零点五"),
        ("10.50", "十点五零"),
        ("3.", "三."),
        (".5", ".五"),
        ("1.2.3", "一点二点三"),
        ("我有3个", "我有三个"),
        ("你好", "你好"),
        ("", ""),
    ]);
}

#[test]
fn rule068_celsius_values_read_as_degrees_with_ling_xia_below_zero() {
    assert_normalized(&[
        ("7℃", "七度"),
        ("7°C", "七度"),
        ("7  ℃", "七度"),
        ("0℃", "零度"),
        ("-7°C", "零下七度"),
        ("\u{2212}7℃", "零下七度"),
        ("-3.5℃", "零下三点五度"),
        ("-36.6°C", "零下三十六点六度"),
        ("1.5℃", "一点五度"),
        ("007℃", "零零七度"),
        ("3.℃", "三.℃"),
        ("7°F", "七°F"),
    ]);
}

#[test]
fn rule069_percentages_read_bai_fen_zhi_before_the_number() {
    assert_normalized(&[
        ("77%", "百分之七十七"),
        ("77％", "百分之七十七"),
        ("150%", "百分之一百五十"),
        ("98.76%", "百分之九十八点七六"),
        ("-7%", "负百分之七"),
        ("\u{2212}7%", "负百分之七"),
        ("-12.5%", "负百分之十二点五"),
        ("0%", "百分之零"),
        ("%", "%"),
        ("7 %", "七 %"),
    ]);
}
