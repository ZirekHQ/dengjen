use crate::common::{assert_pointed, engine, sentences};

#[test]
fn rule_003_bet_kaf_pe_take_another_sound_with_dagesh() {
    assert_pointed(&[
        ("בַּ", "bˈa"),
        ("בַ", "vˈa"),
        ("כַּ", "kˈa"),
        ("כַ", "χˈa"),
        ("פַּ", "pˈa"),
        ("פַ", "fˈa"),
    ]);
}

#[test]
fn rule_003_every_other_letter_has_one_sound() {
    assert_pointed(&[
        ("גַ", "gˈa"),
        ("דַ", "dˈa"),
        ("וַ", "vˈa"),
        ("זַ", "zˈa"),
        ("חַ", "χˈa"),
        ("טַ", "tˈa"),
        ("יַ", "jˈa"),
        ("לַ", "lˈa"),
        ("מַ", "mˈa"),
        ("נַ", "nˈa"),
        ("סַ", "sˈa"),
        ("צַ", "tsˈa"),
        ("קַ", "kˈa"),
        ("רַ", "ʁˈa"),
        ("תַ", "tˈa"),
    ]);
}

#[test]
fn rule_003_final_forms_sound_like_their_base_letter() {
    assert_pointed(&[
        ("אַך", "ʔˈaχ"),
        ("אַם", "ʔˈam"),
        ("אַן", "ʔˈan"),
        ("אַף", "ʔˈaf"),
        ("אַץ", "ʔˈats"),
    ]);
}

#[test]
fn rule_003_shin_dot_and_sin_dot() {
    assert_pointed(&[("שַׁ", "ʃˈa"), ("שַׂ", "sˈa"), ("שַ", "ʃˈa")]);
}

#[test]
fn rule_003_pointed_alef_and_ayin_are_glottal_stops() {
    assert_pointed(&[("אַ", "ʔˈa"), ("עַ", "ʔˈa")]);
}

#[test]
fn rule_003_unpointed_final_alef_and_ayin_are_silent() {
    assert_pointed(&[("בַא", "vˈa"), ("בַע", "vˈa")]);
}

#[test]
fn rule_003_unpointed_alef_and_ayin_before_a_vav_vowel_are_glottal_stops() {
    assert_pointed(&[("אוּ", "ʔˈu"), ("עוֹ", "ʔˈo")]);
}

#[test]
fn rule_003_final_he_is_silent_without_mappiq() {
    assert_pointed(&[("בַה", "vˈa"), ("בַהּ", "vˈah"), ("הַד", "hˈad"), ("הַ", "ˈa")]);
}

#[test]
fn rule_003_geresh_u05f3_makes_affricates() {
    assert_pointed(&[
        ("ג\u{05F3}ִ", "dʒˈi"),
        ("ז\u{05F3}ִ", "ʒˈi"),
        ("צ\u{05F3}ִ", "tʃˈi"),
        ("גִ\u{05F3}", "dʒˈi"),
    ]);
}

#[test]
fn rule_003_ascii_apostrophe_is_not_a_geresh() {
    assert_pointed(&[("גִ'", "gˈi"), ("זִ'", "zˈi"), ("צִ'", "tsˈi")]);
}

#[test]
fn rule_003_precomposed_presentation_form_is_decomposed() {
    assert_pointed(&[("\u{FB31}\u{05B7}", "bˈa")]);
}

#[test]
fn rule_004_each_vowel_point_has_its_vowel() {
    assert_pointed(&[
        ("בָ", "vˈa"),
        ("בַ", "vˈa"),
        ("בֲ", "vˈa"),
        ("בֵ", "vˈe"),
        ("בֶ", "vˈe"),
        ("בֱ", "vˈe"),
        ("בִ", "vˈi"),
        ("בֻ", "vˈu"),
        ("בׇ", "vˈo"),
        ("בֳ", "vˈo"),
        ("בְ", "vˈe"),
    ]);
}

#[test]
fn rule_004_vowel_precedence_when_a_letter_has_two_points() {
    assert_pointed(&[
        ("ב\u{05C7}\u{05BB}", "vˈo"),
        ("ב\u{05BB}\u{05B4}", "vˈu"),
        ("ב\u{05B4}\u{05B5}", "vˈi"),
        ("ב\u{05B6}\u{05B7}", "vˈe"),
        ("ב\u{05B7}\u{05B1}", "vˈa"),
        ("ב\u{05B0}\u{05B9}", "vˈe"),
    ]);
}

#[test]
fn rule_004_holam_male_and_shuruk_on_vav() {
    assert_pointed(&[
        ("בוֹ", "vˈo"),
        ("בוּ", "vˈu"),
        ("וּ", "ˈu"),
        ("וַּ", "vˈa"),
        ("ו\u{05B4}\u{05B9}", "vˈi"),
    ]);
}

#[test]
fn rule_004_holam_haser_for_vav_u05ba_stays_silent() {
    assert_pointed(&[("בַב\u{05BA}", "vˈav")]);
}

#[test]
fn rule_004_holam_on_any_letter_is_o() {
    assert_pointed(&[("לֹא", "lˈo"), ("כֹּל", "kˈol"), ("בֹּקֶר", "bˈokeʁ")]);
}

#[test]
fn rule_004_holam_before_a_silent_letter_or_shin() {
    assert_pointed(&[("רֹאשׁ", "ʁˈoʃ"), ("מֹשֶׁה", "moʃˈe")]);
}

#[test]
fn rule_004_holam_on_vav_with_dagesh_is_vo() {
    assert_pointed(&[("וֹּ", "vˈo")]);
}

#[test]
fn rule_005_words_are_built_into_syllables() {
    assert_pointed(&[("דָּבָר", "dˈavaʁ"), ("תּוֹרָה", "toʁˈa"), ("מַלְכָּה", "malkˈa")]);
}

#[test]
fn rule_005_hiriq_followed_by_bare_yod_is_one_i() {
    assert_pointed(&[("בִי", "vˈi"), ("אִי", "ʔˈi"), ("בִיַ", "vijˈa")]);
}

#[test]
fn rule_005_trailing_consonants_join_the_last_syllable() {
    assert_pointed(&[("בַת", "vˈat"), ("בַשׁ", "vˈaʃ")]);
}

#[test]
fn rule_005_consonant_after_a_silent_sheva_at_word_end_is_spoken() {
    assert_pointed(&[("בַרְת", "vˈaʁt")]);
}

#[test]
fn rule_005_cantillation_marks_are_removed() {
    assert_pointed(&[("בַּ\u{0591}ת", "bˈat"), ("ב\u{05AF}ַ", "vˈa")]);
}

#[test]
fn rule_005_final_het_and_ayin_with_patah_have_no_furtive_patah() {
    assert_pointed(&[("רוּחַ", "ʁuχˈa"), ("רֵעַ", "ʁeʔˈa")]);
}

#[test]
fn rule_005_silent_alef_or_ayin_with_sheva_at_word_end_does_not_move_stress() {
    assert_pointed(&[("תֵּשֵאְ", "teʃˈe"), ("תֵּשֵעְ", "teʃˈe")]);
}

#[test]
fn rule_005_words_are_joined_by_one_space() {
    assert_pointed(&[("  בַּת \n\t בַּת  ", "bˈat bˈat")]);
}

#[test]
fn rule_005_digits_and_latin_words_leave_nothing_behind() {
    let engine = engine("patah");
    assert_eq!(sentences(&engine, "בַּת 12 בַּת"), ["bˈat bˈat"]);
    assert_eq!(sentences(&engine, "בַּת hello"), ["bˈat"]);
    assert!(sentences(&engine, "12 34").is_empty());
}

#[test]
fn rule_005_text_with_no_sound_yields_no_sentence() {
    let engine = engine("none");
    for text in ["", "12", "hello", "דג", "."] {
        assert!(sentences(&engine, text).is_empty(), "input {text:?}");
    }
}

#[test]
fn rule_005_word_the_model_leaves_unpointed_is_dropped() {
    assert_eq!(sentences(&engine("none"), "בַּת דג"), ["bˈat"]);
}

#[test]
fn rule_052_sheva_at_word_start_is_e() {
    assert_pointed(&[("בְּרִית", "bˈeʁit"), ("שְׁמַע", "ʃˈema")]);
}

#[test]
fn rule_052_single_sheva_mid_word_is_silent() {
    assert_pointed(&[("מַלְכִּי", "malkˈi")]);
}

#[test]
fn rule_052_second_of_two_shevas_is_e() {
    assert_pointed(&[("יִשְׁמְרוּ", "jiʃmeʁˈu")]);
}

#[test]
fn rule_052_sheva_with_dagesh_mid_word_is_e() {
    assert_pointed(&[("דִבְּרוּ", "dibeʁˈu")]);
}

#[test]
fn rule_052_final_sheva_after_a_silent_sheva_is_e() {
    assert_pointed(&[("בַרְתְ", "vaʁtˈe")]);
}

#[test]
fn rule_053_two_syllables_ending_in_a_consonant_stress_the_first() {
    assert_pointed(&[("שָׁלוֹם", "ʃˈalom"), ("מֶלֶךְ", "mˈeleχ")]);
}

#[test]
fn rule_053_open_final_syllable_and_longer_words_stress_the_last() {
    assert_pointed(&[("אַתָּה", "ʔatˈa"), ("דְּבָרִים", "devaʁˈim")]);
}

#[test]
fn rule_053_unrealized_final_glottal_stop_still_closes_the_syllable() {
    assert_pointed(&[("אַבָּא", "ʔˈaba")]);
}

#[test]
fn rule_053_glottal_stop_without_a_following_vowel_is_removed() {
    assert_pointed(&[("רִאשׁוֹן", "ʁˈiʃon")]);
}
