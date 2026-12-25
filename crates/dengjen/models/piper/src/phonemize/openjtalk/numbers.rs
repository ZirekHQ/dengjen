//! Spoken forms for signed numbers, bare decimals and currency amounts.

use super::characters::{
    currency_unit, is_decimal_point, is_digit_or_latin, is_ja_digit, is_ja_magnitude, is_katakana,
    is_katakana_or_kanji, is_numeral, is_range_separator, is_reference_label, is_unit_symbol,
    sign_word, COUNTER_UNITS,
};

/// Rewrites signs (`-12.5`), decimals without an integer part (`.5`) and currency symbols
/// (`¥100`, `$25`, `5€`) into words that OpenJTalk reads.
///
/// Digit sequences with leading zeros (`012`) stay as they are, because OpenJTalk reads them itself.
pub(super) fn normalize_numbers_and_currency(text: &str) -> String {
    let chars = fill_leading_zeros(text);
    let mut out = String::with_capacity(text.len() + 16);
    let mut cursor = 0;
    while let Some(&ch) = chars.get(cursor) {
        cursor = rewrite_at(&mut out, &chars, cursor, ch);
    }
    out
}

fn fill_leading_zeros(text: &str) -> Vec<char> {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .flat_map(|(at, &c)| {
            let zero = is_bare_decimal_point(&chars, at).then_some('0');
            zero.into_iter().chain([c])
        })
        .collect()
}

fn is_bare_decimal_point(chars: &[char], at: usize) -> bool {
    let joins_previous = char_before(chars, at)
        .is_some_and(|p| is_digit_or_latin(p) || is_decimal_point(p) || is_reference_label(p));
    char_at(chars, at).is_some_and(is_decimal_point)
        && is_digit_at(chars, at + 1)
        && !joins_previous
}

/// Writes the spoken form of what starts at `cursor` and returns the position after it.
fn rewrite_at(out: &mut String, chars: &[char], cursor: usize, ch: char) -> usize {
    // A suffix symbol must not also prefix the next number (`5€ 10`).
    if let Some(unit) = trailing_currency_unit(chars, cursor) {
        out.push_str(unit);
        return cursor + 1;
    }
    let can_open = opens_sign(chars, cursor);
    if let Some(next) = rewrite_currency(out, chars, cursor, can_open) {
        return next;
    }
    let is_sign = can_open && consume_number_span(chars, cursor + 1).is_some();
    match sign_word(ch).filter(|_| is_sign) {
        Some(word) => out.push_str(word),
        None => out.push(ch),
    }
    cursor + 1
}

fn trailing_currency_unit(chars: &[char], cursor: usize) -> Option<&'static str> {
    char_before(chars, cursor).filter(|&c| is_ja_digit(c) || is_ja_magnitude(c))?;
    currency_unit(char_at(chars, cursor)?)
}

fn rewrite_currency(
    out: &mut String,
    chars: &[char],
    cursor: usize,
    can_open: bool,
) -> Option<usize> {
    can_open
        .then(|| rewrite_signed_currency(out, chars, cursor))
        .flatten()
        .or_else(|| rewrite_prefix_currency(out, chars, cursor))
}

fn rewrite_signed_currency(out: &mut String, chars: &[char], cursor: usize) -> Option<usize> {
    let sign = sign_word(char_at(chars, cursor)?)?;
    let unit = currency_unit(char_at(chars, cursor + 1)?)?;
    let start = skip_spaces(chars, cursor + 2);
    let end = consume_currency_amount(chars, start)?;
    Some(emit_amount(out, chars, Some(sign), start, end, unit))
}

fn rewrite_prefix_currency(out: &mut String, chars: &[char], cursor: usize) -> Option<usize> {
    let unit = currency_unit(char_at(chars, cursor)?)?;
    let after = skip_spaces(chars, cursor + 1);
    let sign = char_at(chars, after).and_then(sign_word);
    let start = after + usize::from(sign.is_some());
    let end = consume_currency_amount(chars, start)?;
    Some(emit_amount(out, chars, sign, start, end, unit))
}

fn emit_amount(
    out: &mut String,
    chars: &[char],
    sign: Option<&str>,
    start: usize,
    end: usize,
    unit: &str,
) -> usize {
    out.extend(sign);
    out.extend(chars.get(start..end).into_iter().flatten());
    if !starts_with_unit(chars, end, unit) {
        out.push_str(unit);
    }
    end
}

fn consume_currency_amount(chars: &[char], start: usize) -> Option<usize> {
    consume_amount_span(chars, start).filter(|&end| !has_latin_magnitude(chars, end))
}

/// Returns the end of a number or of a range of numbers (`100-200`).
fn consume_amount_span(chars: &[char], start: usize) -> Option<usize> {
    let end = consume_number_span(chars, start)?;
    let upper = char_at(chars, end)
        .filter(|&c| is_range_separator(c))
        .and_then(|_| consume_number_span(chars, end + 1));
    Some(upper.unwrap_or(end))
}

fn consume_number_span(chars: &[char], start: usize) -> Option<usize> {
    is_digit_at(chars, start).then(|| {
        (start + 1..chars.len())
            .find(|&at| !continues_number(chars, at))
            .unwrap_or(chars.len())
    })
}

fn continues_number(chars: &[char], at: usize) -> bool {
    char_at(chars, at).is_some_and(|c| {
        is_ja_digit(c)
            || is_ja_magnitude(c)
            || is_thousands_separator(chars, at)
            || (is_decimal_point(c) && is_digit_at(chars, at + 1))
    })
}

fn is_thousands_separator(chars: &[char], at: usize) -> bool {
    matches!(chars.get(at), Some(',' | '\u{FF0C}'))
        && (1..=3).all(|offset| is_digit_at(chars, at + offset))
        && !is_digit_at(chars, at + 4)
}

fn has_latin_magnitude(chars: &[char], end: usize) -> bool {
    let start = skip_spaces(chars, end);
    let word: String = chars
        .iter()
        .skip(start)
        .take_while(|c| c.is_ascii_alphabetic())
        .map(char::to_ascii_lowercase)
        .collect();
    match word.as_str() {
        // A spaced or katakana-prefixing letter starts a word (`Tシャツ`).
        "k" | "m" | "b" | "t" => start == end && !char_at(chars, end + 1).is_some_and(is_katakana),
        "bn" | "mn" | "thousand" | "million" | "billion" | "trillion" => true,
        _ => false,
    }
}

/// Whether a sign at `cursor` belongs to the number after it, instead of joining two things.
fn opens_sign(chars: &[char], cursor: usize) -> bool {
    !follows_value_or_code(chars, cursor)
        && !follows_numbered_parenthesis(chars, cursor)
        && !repeats_unit(chars, cursor)
        && !is_name_hyphen(chars, cursor)
}

fn follows_value_or_code(chars: &[char], cursor: usize) -> bool {
    char_before(chars, cursor).is_some_and(|prev| {
        is_digit_or_latin(prev)
            || is_numeral(prev)
            || is_unit_symbol(prev)
            || trailing_currency_unit(chars, cursor - 1).is_some()
            || follows_counted_unit(chars, cursor)
    })
}

fn follows_counted_unit(chars: &[char], cursor: usize) -> bool {
    COUNTER_UNITS.iter().any(|unit| {
        strip_trailing_unit(chars, cursor, unit)
            .and_then(|start| char_before(chars, start))
            .is_some_and(is_numeral)
    })
}

fn strip_trailing_unit(chars: &[char], end: usize, unit: &str) -> Option<usize> {
    let start = end.checked_sub(unit.chars().count())?;
    starts_with_unit(chars, start, unit).then_some(start)
}

fn follows_numbered_parenthesis(chars: &[char], cursor: usize) -> bool {
    let before = chars.get(..cursor).unwrap_or_default();
    matches!(before, [.., digit, ')' | '）'] if is_ja_digit(*digit))
}

/// Whether the number after the hyphen repeats the unit of the number before it
/// (`10代-20代`, `10時半-11時`).
fn repeats_unit(chars: &[char], cursor: usize) -> bool {
    let Some(after) = consume_number_span(chars, cursor + 1)
        .and_then(|end| char_at(chars, end))
        .filter(|c| c.is_alphabetic())
    else {
        return false;
    };
    let before = chars.get(..cursor).unwrap_or_default();
    before
        .iter()
        .rposition(|&c| is_numeral(c))
        .and_then(|at| before.get(at + 1..)?.split_first())
        .is_some_and(|(&unit, suffix)| {
            unit == after && suffix.iter().copied().all(is_katakana_or_kanji)
        })
}

/// Whether the hyphen joins a katakana name to its number (`コロナ-19`).
fn is_name_hyphen(chars: &[char], cursor: usize) -> bool {
    matches!(chars.get(cursor), Some('-' | '\u{FF0D}'))
        && follows_bare_name(chars, cursor)
        && is_name_number(chars, cursor + 1)
}

fn follows_bare_name(chars: &[char], cursor: usize) -> bool {
    let before = chars.get(..cursor).unwrap_or_default();
    let mut rest = before.iter().rev().skip_while(|&&c| is_katakana(c));
    before.last().copied().is_some_and(is_katakana) && !rest.next().is_some_and(|&c| is_numeral(c))
}

fn is_name_number(chars: &[char], start: usize) -> bool {
    consume_number_span(chars, start).is_some_and(|end| {
        let digits = chars.get(start..end).unwrap_or_default();
        !digits.iter().copied().any(is_decimal_point) && !is_quantified(chars, end)
    })
}

fn is_quantified(chars: &[char], end: usize) -> bool {
    char_at(chars, end).is_some_and(is_unit_symbol)
        || COUNTER_UNITS
            .iter()
            .any(|&unit| unit != "号" && starts_with_unit(chars, end, unit))
}

fn starts_with_unit(chars: &[char], pos: usize, unit: &str) -> bool {
    unit.chars()
        .enumerate()
        .all(|(offset, u)| char_at(chars, pos + offset) == Some(u))
}

fn skip_spaces(chars: &[char], from: usize) -> usize {
    let spaces = chars
        .iter()
        .skip(from)
        .take_while(|&&c| c == ' ' || c == '\u{3000}')
        .count();
    from + spaces
}

fn is_digit_at(chars: &[char], at: usize) -> bool {
    char_at(chars, at).is_some_and(is_ja_digit)
}

fn char_at(chars: &[char], at: usize) -> Option<char> {
    chars.get(at).copied()
}

fn char_before(chars: &[char], at: usize) -> Option<char> {
    char_at(chars, at.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_numbers_and_currency_preserves_signs_decimals_leading_zeros_and_units() {
        assert_normalizes(&[
            ("-12.5", "マイナス12.5"),
            ("+3.5", "プラス3.5"),
            ("気温は-12.5度", "気温はマイナス12.5度"),
            ("3時は-5度", "3時はマイナス5度"),
            ("前年比-3.2%", "前年比マイナス3.2%"),
            ("2023年比-3.2%", "2023年比マイナス3.2%"),
            ("第3四半期-5%", "第3四半期マイナス5%"),
            ("約-100円", "約マイナス100円"),
            ("3テスト-5", "3テストマイナス5"),
            ("012", "012"),
            ("¥100", "100円"),
            ("￥1,200", "1,200円"),
            ("¥100円", "100円"),
            ("¥100万", "100万円"),
            ("$5億", "5億ドル"),
            ("￥3億円", "3億円"),
            ("¥2兆", "2兆円"),
            ("¥1億5000万", "1億5000万円"),
            ("-¥100", "マイナス100円"),
            ("-¥100万", "マイナス100万円"),
            ("¥-100", "マイナス100円"),
            ("$12.5", "12.5ドル"),
            ("€50", "50ユーロ"),
            ("£20", "20ポンド"),
            ("2026-12-07", "2026-12-07"),
            ("3時－5時", "3時－5時"),
            ("1時間-2時間", "1時間-2時間"),
            ("2週間-3週間", "2週間-3週間"),
            ("1か月-3か月", "1か月-3か月"),
            ("2ヶ所-3ヶ所", "2ヶ所-3ヶ所"),
            ("10円-20円", "10円-20円"),
            ("¥10-¥20", "10円-20円"),
            ("100ドル-200ドル", "100ドル-200ドル"),
            ("1ページ-5ページ", "1ページ-5ページ"),
            ("10%-20%", "10%-20%"),
            ("三時－五時", "三時－五時"),
            ("A-1", "A-1"),
            ("Ａ－１", "Ａ－１"),
            ("ＪＲ－１", "ＪＲ－１"),
            ("ａ－１", "ａ－１"),
        ]);
    }

    #[track_caller]
    fn assert_normalizes(cases: &[(&str, &str)]) {
        for (input, expected) in cases {
            assert_eq!(normalize_numbers_and_currency(input), *expected, "{input}");
        }
    }

    #[track_caller]
    fn assert_unchanged(inputs: &[&str]) {
        for input in inputs {
            assert_eq!(normalize_numbers_and_currency(input), *input, "{input}");
        }
    }

    #[test]
    fn numbers_without_an_integer_part_get_a_leading_zero() {
        assert_normalizes(&[
            (".5", "0.5"),
            ("-.5", "マイナス0.5"),
            (".5%", "0.5%"),
            ("$.50", "0.50ドル"),
            ("約．5", "約0．5"),
        ]);
        assert_unchanged(&["No.5", "...5", "192.168.0.1"]);
    }

    #[test]
    fn spaced_suffix_and_ranged_currency_amounts_are_spoken_after_the_number() {
        assert_normalizes(&[
            ("¥ 100", "100円"),
            ("¥　100", "100円"),
            ("US$ 5", "US5ドル"),
            ("₩100", "100ウォン"),
            ("5€", "5ユーロ"),
            ("¥100-200", "100-200円"),
            ("¥100万〜200万", "100万〜200万円"),
            ("$5～10", "5～10ドル"),
            ("¥100-200円", "100-200円"),
        ]);
    }

    #[test]
    fn currency_amounts_with_latin_magnitudes_are_left_unchanged() {
        assert_unchanged(&["$100K", "$1.5B", "$5 million", "-$100K", "$3bn"]);
    }

    #[test]
    fn a_comma_joins_digits_only_as_a_thousands_group() {
        assert_normalizes(&[
            ("$25，3人分", "25ドル，3人分"),
            ("$1,200", "1,200ドル"),
            ("$1,200,000", "1,200,000ドル"),
            ("$12,3456", "12ドル,3456"),
        ]);
    }

    #[test]
    fn hyphens_between_repeated_units_are_ranges() {
        assert_unchanged(&[
            "10代-20代",
            "5年生-6年生",
            "10時半-11時",
            "1回目-3回目",
            "3万円台-4万円台",
            "10代-20代の方",
        ]);
        assert_normalizes(&[
            ("3時は-5度", "3時はマイナス5度"),
            ("2、-3、", "2、マイナス3、"),
        ]);
    }

    #[test]
    fn hyphens_in_names_and_phone_numbers_are_not_minus() {
        assert_unchanged(&["コロナ-19", "アポロ-11号", "(03)-1234", "（03）-1234"]);
        assert_normalizes(&[
            ("は-5", "はマイナス5"),
            ("気温-5", "気温マイナス5"),
            ("インフレ-2%", "インフレマイナス2%"),
            ("レート-0.5", "レートマイナス0.5"),
            ("エアコン−5", "エアコンマイナス5"),
            ("(参考)-5%", "(参考)マイナス5%"),
        ]);
    }

    #[test]
    fn a_minus_is_kept_when_words_separate_it_from_an_earlier_matching_unit() {
        assert_normalizes(&[
            ("5度から-3度", "5度からマイナス3度"),
            ("5度、-3度", "5度、マイナス3度"),
            ("5度、夜は-3度", "5度、夜はマイナス3度"),
            ("10点、+5点", "10点、プラス5点"),
        ]);
    }

    #[test]
    fn a_minus_before_a_counted_or_priced_number_after_katakana_is_kept() {
        assert_normalizes(&[
            ("クーポン-500円", "クーポンマイナス500円"),
            ("コスト-10万円", "コストマイナス10万円"),
        ]);
        assert_unchanged(&["アポロ-11の", "コロナ-19感染"]);
    }

    #[test]
    fn a_letter_starting_a_japanese_word_is_not_a_magnitude() {
        assert_normalizes(&[
            ("¥500 Tシャツ", "500円 Tシャツ"),
            ("¥800 Bランチ", "800円 Bランチ"),
            ("¥500Mサイズ", "500円Mサイズ"),
        ]);
        assert_unchanged(&["$5Mの予算", "$5 billion"]);
    }

    #[test]
    fn a_currency_symbol_after_a_number_does_not_prefix_the_next_number() {
        assert_normalizes(&[("5€ 10個", "5ユーロ 10個"), ("1€ 2€", "1ユーロ 2ユーロ")]);
    }

    #[test]
    fn a_hyphen_after_a_suffix_currency_symbol_is_not_a_minus_sign() {
        assert_normalizes(&[
            ("5€-10€", "5ユーロ-10ユーロ"),
            ("5$-10$", "5ドル-10ドル"),
            ("1£-2£", "1ポンド-2ポンド"),
        ]);
    }

    #[test]
    fn a_dot_after_a_reference_label_is_not_a_decimal_point() {
        assert_unchanged(&["図.1", "表.2", "問.3"]);
        assert_normalizes(&[("打率.333", "打率0.333")]);
    }
}
