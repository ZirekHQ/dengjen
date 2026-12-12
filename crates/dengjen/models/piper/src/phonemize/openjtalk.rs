use dengjen_tts_core::{DengjenError, DengjenResult};

pub(crate) type SegmentPhonemes = (Vec<(String, [i64; 3])>, &'static str);

fn parse_prosody_triplet(item: &str) -> Option<[i64; 3]> {
    let (a1, rest) = item.split_once(',')?;
    let (a2, a3) = rest.split_once(',')?;
    Some([a1.parse().ok()?, a2.parse().ok()?, a3.parse().ok()?])
}

fn parse_prosody_row(item: &str) -> DengjenResult<[i64; 3]> {
    parse_prosody_triplet(item).ok_or_else(|| {
        DengjenError::PhonemizationError(format!("Malformed OpenJTalk inline prosody row `{item}`"))
    })
}

/// Returns the visible phonemes without reading any inline prosody trailer.
pub(crate) fn strip_inline_prosody(phonemes: &str) -> &str {
    phonemes
        .split_once('\t')
        .map_or(phonemes, |(clean, _)| clean)
}

/// Splits an OpenJTalk phoneme string into its visible phoneme prefix and optional inline
/// `[a1, a2, a3]` Kurihara prosody trailer (`"{phonemes}\t{a1},{a2},{a3};..."`).
///
/// Untagged strings (without `\t`) return `Ok(None)`; strings carrying an empty or unparseable
/// trailer return `Err(DengjenError::PhonemizationError(_))`.
pub(crate) fn split_inline_prosody(phonemes: &str) -> (&str, DengjenResult<Option<Vec<[i64; 3]>>>) {
    let Some((clean, raw)) = phonemes.split_once('\t') else {
        return (phonemes, Ok(None));
    };
    if raw.is_empty() {
        return (
            clean,
            Err(DengjenError::PhonemizationError(
                "Empty OpenJTalk inline prosody trailer".to_string(),
            )),
        );
    }
    let rows: DengjenResult<Vec<[i64; 3]>> = raw.split(';').map(parse_prosody_row).collect();
    (clean, rows.map(Some))
}

pub(crate) fn attach_inline_prosody(sentence: &str, prosody: &[[i64; 3]]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(sentence.len() + 1 + prosody.len() * 8);
    out.push_str(sentence);
    out.push('\t');
    for (idx, &[a1, a2, a3]) in prosody.iter().enumerate() {
        if idx > 0 {
            out.push(';');
        }
        let _ = write!(out, "{a1},{a2},{a3}");
    }
    out
}

pub(crate) fn format_sentence_output(
    sentence: String,
    prosody: &[[i64; 3]],
    records_prosody: bool,
) -> String {
    if records_prosody {
        attach_inline_prosody(&sentence, prosody)
    } else {
        sentence
    }
}

#[cfg(any(test, feature = "japanese"))]
pub(crate) mod kurihara {
    use dengjen_tts_core::{DengjenError, DengjenResult};
    use std::collections::HashMap;

    const BILABIAL: &[&str] = &["m", "my", "b", "by", "p", "py"];
    const ALVEOLAR: &[&str] = &["n", "ny", "t", "ty", "d", "dy", "ts", "ch"];
    const VELAR: &[&str] = &["k", "ky", "kw", "g", "gy", "gw"];
    const SKIP_TOKENS: &[&str] = &["_", "#", "[", "]", "^", "$", "?", "?!", "?.", "?~"];

    /// Maps multi-character Japanese OpenJTalk tokens to Piper-Plus Private Use Area codepoints
    /// (`U+E000..=U+E01C`).
    pub(crate) fn token_to_pua(token: &str) -> Option<char> {
        super::super::pua::japanese_token_to_pua(token)
    }

    pub(crate) fn strip_control_chars(text: &str) -> String {
        text.chars()
            .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
            .collect()
    }

    fn is_ja_digit(c: char) -> bool {
        c.is_ascii_digit() || ('\u{FF10}'..='\u{FF19}').contains(&c)
    }

    fn is_ja_magnitude(c: char) -> bool {
        matches!(c, '十' | '百' | '千' | '万' | '億' | '兆' | '京')
    }

    fn is_kanji_numeral(c: char) -> bool {
        is_ja_magnitude(c)
            || matches!(
                c,
                '〇' | '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九'
            )
    }

    const COUNTER_UNITS: &[&str] = &[
        "時間",
        "分間",
        "秒間",
        "日間",
        "週間",
        "年間",
        "ヶ月",
        "か月",
        "カ月",
        "ヵ月",
        "ケ月",
        "ヶ所",
        "か所",
        "カ所",
        "箇所",
        "世紀",
        "丁目",
        "番地",
        "時",
        "分",
        "秒",
        "日",
        "月",
        "年",
        "週",
        "円",
        "銭",
        "ドル",
        "ユーロ",
        "ポンド",
        "セント",
        "ウォン",
        "元",
        "パーセント",
        "ポイント",
        "ページ",
        "キロ",
        "メートル",
        "センチ",
        "ミリ",
        "グラム",
        "リットル",
        "ワット",
        "ボルト",
        "ヘルツ",
        "バイト",
        "つ",
        "個",
        "人",
        "名",
        "回",
        "件",
        "本",
        "枚",
        "冊",
        "台",
        "階",
        "番",
        "号",
        "歳",
        "才",
        "度",
        "倍",
        "割",
        "章",
        "節",
        "巻",
        "話",
        "泊",
        "室",
        "席",
        "点",
        "位",
        "級",
        "段",
    ];

    fn is_unit_symbol(c: char) -> bool {
        matches!(
            c,
            '%' | '％' | '℃' | '℉' | '°' | '²' | '³' | '㎞' | '㎏' | '㎝' | '㎜' | '㎡'
        )
    }

    fn sign_word(c: char) -> Option<&'static str> {
        match c {
            '-' | '\u{2212}' | '\u{FF0D}' => Some("マイナス"),
            '+' | '\u{FF0B}' => Some("プラス"),
            _ => None,
        }
    }

    fn currency_unit(c: char) -> Option<&'static str> {
        match c {
            '\u{00A5}' | '\u{FFE5}' => Some("円"),
            '$' | '\u{FF04}' => Some("ドル"),
            '\u{20AC}' => Some("ユーロ"),
            '\u{00A3}' | '\u{FFE1}' => Some("ポンド"),
            '\u{20A9}' | '\u{FFE6}' => Some("ウォン"),
            _ => None,
        }
    }

    fn is_digit_at(chars: &[char], at: usize) -> bool {
        chars.get(at).copied().is_some_and(is_ja_digit)
    }

    fn is_decimal_point(c: char) -> bool {
        matches!(c, '.' | '\u{FF0E}')
    }

    fn is_thousands_separator(chars: &[char], at: usize) -> bool {
        matches!(chars.get(at), Some(',' | '\u{FF0C}'))
            && (1..=3).all(|offset| is_digit_at(chars, at + offset))
            && !is_digit_at(chars, at + 4)
    }

    fn continues_number(chars: &[char], at: usize) -> bool {
        let Some(&c) = chars.get(at) else {
            return false;
        };
        is_ja_digit(c)
            || is_ja_magnitude(c)
            || is_thousands_separator(chars, at)
            || (is_decimal_point(c) && is_digit_at(chars, at + 1))
    }

    fn consume_number_span(chars: &[char], start: usize) -> Option<usize> {
        is_digit_at(chars, start).then(|| {
            (start + 1..chars.len())
                .find(|&at| !continues_number(chars, at))
                .unwrap_or(chars.len())
        })
    }

    fn is_reference_label(c: char) -> bool {
        matches!(
            c,
            '図' | '表' | '問' | '式' | '注' | '項' | '条' | '章' | '節'
        )
    }

    fn is_bare_decimal_point(chars: &[char], at: usize) -> bool {
        let joins_previous = at
            .checked_sub(1)
            .and_then(|i| chars.get(i))
            .is_some_and(|&p| {
                is_word_char_before_sign(p) || is_decimal_point(p) || is_reference_label(p)
            });
        chars.get(at).copied().is_some_and(is_decimal_point)
            && is_digit_at(chars, at + 1)
            && !joins_previous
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

    fn is_word_char_before_sign(c: char) -> bool {
        is_ja_digit(c)
            || c.is_ascii_alphabetic()
            || ('\u{FF21}'..='\u{FF3A}').contains(&c)
            || ('\u{FF41}'..='\u{FF5A}').contains(&c)
    }

    fn strip_trailing_unit(chars: &[char], end: usize, unit: &str) -> Option<usize> {
        let start = end.checked_sub(unit.chars().count())?;
        starts_with_unit(chars, start, unit).then_some(start)
    }

    fn follows_counted_unit(chars: &[char], cursor: usize) -> bool {
        COUNTER_UNITS.iter().any(|unit| {
            strip_trailing_unit(chars, cursor, unit).is_some_and(|start| {
                start
                    .checked_sub(1)
                    .and_then(|i| chars.get(i))
                    .copied()
                    .is_some_and(|c| is_ja_digit(c) || is_kanji_numeral(c))
            })
        })
    }

    fn follows_value_or_code(chars: &[char], cursor: usize) -> bool {
        let Some(&prev) = cursor.checked_sub(1).and_then(|i| chars.get(i)) else {
            return false;
        };
        is_word_char_before_sign(prev)
            || is_kanji_numeral(prev)
            || is_unit_symbol(prev)
            || trailing_currency_unit(chars, cursor - 1).is_some()
            || follows_counted_unit(chars, cursor)
    }

    fn starts_with_unit(chars: &[char], pos: usize, unit: &str) -> bool {
        unit.chars()
            .enumerate()
            .all(|(offset, u)| chars.get(pos + offset).copied() == Some(u))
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
        out.extend(chars.get(start..end).into_iter().flatten().copied());
        if !starts_with_unit(chars, end, unit) {
            out.push_str(unit);
        }
        end
    }

    fn skip_spaces(chars: &[char], from: usize) -> usize {
        let spaces = chars
            .iter()
            .skip(from)
            .take_while(|&&c| c == ' ' || c == '\u{3000}')
            .count();
        from + spaces
    }

    fn is_range_separator(c: char) -> bool {
        matches!(
            c,
            '-' | '~' | '\u{FF0D}' | '\u{2013}' | '\u{301C}' | '\u{FF5E}'
        )
    }

    fn consume_amount_span(chars: &[char], start: usize) -> Option<usize> {
        let end = consume_number_span(chars, start)?;
        let upper = chars
            .get(end)
            .filter(|&&c| is_range_separator(c))
            .and_then(|_| consume_number_span(chars, end + 1));
        Some(upper.unwrap_or(end))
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
            "k" | "m" | "b" | "t" => {
                start == end && !chars.get(end + 1).copied().is_some_and(is_katakana)
            }
            "bn" | "mn" | "thousand" | "million" | "billion" | "trillion" => true,
            _ => false,
        }
    }

    fn consume_currency_amount(chars: &[char], start: usize) -> Option<usize> {
        consume_amount_span(chars, start).filter(|&end| !has_latin_magnitude(chars, end))
    }

    fn try_rewrite_signed_currency(
        out: &mut String,
        chars: &[char],
        cursor: usize,
    ) -> Option<usize> {
        let sign = sign_word(*chars.get(cursor)?)?;
        let unit = chars.get(cursor + 1).copied().and_then(currency_unit)?;
        let start = skip_spaces(chars, cursor + 2);
        let end = consume_currency_amount(chars, start)?;
        Some(emit_amount(out, chars, Some(sign), start, end, unit))
    }

    fn try_rewrite_prefix_currency(
        out: &mut String,
        chars: &[char],
        cursor: usize,
    ) -> Option<usize> {
        let unit = currency_unit(*chars.get(cursor)?)?;
        let after = skip_spaces(chars, cursor + 1);
        let sign = chars.get(after).copied().and_then(sign_word);
        let start = after + usize::from(sign.is_some());
        let end = consume_currency_amount(chars, start)?;
        Some(emit_amount(out, chars, sign, start, end, unit))
    }

    fn trailing_currency_unit(chars: &[char], cursor: usize) -> Option<&'static str> {
        let prev = *chars.get(cursor.checked_sub(1)?)?;
        (is_ja_digit(prev) || is_ja_magnitude(prev)).then_some(())?;
        currency_unit(*chars.get(cursor)?)
    }

    fn follows_numbered_parenthesis(chars: &[char], cursor: usize) -> bool {
        let before = chars.get(..cursor).unwrap_or_default();
        matches!(before, [.., digit, ')' | '）'] if is_ja_digit(*digit))
    }

    fn is_unit_suffix(c: char) -> bool {
        is_katakana(c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)
    }

    /// Whether the number after the hyphen repeats the unit of the number before it
    /// (`10代-20代`, `10時半-11時`).
    fn repeats_unit(chars: &[char], cursor: usize) -> bool {
        let Some(&after) = consume_number_span(chars, cursor + 1)
            .and_then(|end| chars.get(end))
            .filter(|c| c.is_alphabetic())
        else {
            return false;
        };
        let before = chars.get(..cursor).unwrap_or_default();
        before
            .iter()
            .rposition(|&c| is_ja_digit(c) || is_kanji_numeral(c))
            .and_then(|at| before.get(at + 1..)?.split_first())
            .is_some_and(|(&unit, suffix)| {
                unit == after && suffix.iter().copied().all(is_unit_suffix)
            })
    }

    fn is_katakana(c: char) -> bool {
        matches!(c, '\u{30A1}'..='\u{30FA}' | '\u{30FC}' | '\u{FF66}'..='\u{FF9F}')
    }

    fn follows_bare_name(chars: &[char], cursor: usize) -> bool {
        let before = chars.get(..cursor).unwrap_or_default();
        let mut rest = before.iter().rev().skip_while(|&&c| is_katakana(c));
        before.last().copied().is_some_and(is_katakana)
            && !rest
                .next()
                .is_some_and(|&c| is_ja_digit(c) || is_kanji_numeral(c))
    }

    fn is_quantified(chars: &[char], end: usize) -> bool {
        chars.get(end).copied().is_some_and(is_unit_symbol)
            || COUNTER_UNITS
                .iter()
                .any(|&unit| unit != "号" && starts_with_unit(chars, end, unit))
    }

    fn is_name_number(chars: &[char], start: usize) -> bool {
        consume_number_span(chars, start).is_some_and(|end| {
            let digits = chars.get(start..end).unwrap_or_default();
            !digits.iter().copied().any(is_decimal_point) && !is_quantified(chars, end)
        })
    }

    /// A hyphen joining a katakana name to its number (`コロナ-19`).
    fn is_name_hyphen(chars: &[char], cursor: usize) -> bool {
        matches!(chars.get(cursor), Some('-' | '\u{FF0D}'))
            && follows_bare_name(chars, cursor)
            && is_name_number(chars, cursor + 1)
    }

    fn opens_sign(chars: &[char], cursor: usize) -> bool {
        !follows_value_or_code(chars, cursor)
            && !follows_numbered_parenthesis(chars, cursor)
            && !repeats_unit(chars, cursor)
            && !is_name_hyphen(chars, cursor)
    }

    fn rewrite_at(out: &mut String, chars: &[char], cursor: usize, ch: char) -> usize {
        // A suffix symbol must not also prefix the next number (`5€ 10`).
        if let Some(unit) = trailing_currency_unit(chars, cursor) {
            out.push_str(unit);
            return cursor + 1;
        }
        let can_open = opens_sign(chars, cursor);
        if let Some(next) = can_open
            .then(|| try_rewrite_signed_currency(out, chars, cursor))
            .flatten()
            .or_else(|| try_rewrite_prefix_currency(out, chars, cursor))
        {
            return next;
        }
        let sign =
            sign_word(ch).filter(|_| can_open && consume_number_span(chars, cursor + 1).is_some());
        match sign {
            Some(word) => out.push_str(word),
            None => out.push(ch),
        }
        cursor + 1
    }

    /// Normalizes signed numeric literals (`-12.5`, `+3.5`), decimals without an integer part
    /// (`.5`) and currency symbols (`¥100`, `$25`, `5€`, `₩100`) into spoken Japanese forms before
    /// `jpreprocess` tokenization, while leaving leading-zero digit sequences (`012`) intact for
    /// OpenJTalk's native digit rules.
    pub(crate) fn normalize_numbers_and_currency(text: &str) -> String {
        let chars = fill_leading_zeros(text);
        let mut out = String::with_capacity(text.len() + 16);
        let mut cursor = 0usize;
        while let Some(&ch) = chars.get(cursor) {
            cursor = rewrite_at(&mut out, &chars, cursor, ch);
        }
        out
    }

    /// Splits Japanese text into sentences while keeping multi-character trailing question/emphasis
    /// clusters (`?!`, `！？`, `？！`, `?.`, `。？`, `？。`, `?~`, `～？`, `？～`) attached to the
    /// sentence they terminate.
    pub(crate) fn split_sentences(text: &str) -> Vec<&str> {
        let mut sentences = Vec::new();
        let mut start = 0usize;
        let mut iter = text.char_indices().peekable();

        while let Some((idx, ch)) = iter.next() {
            if ch == '\n' {
                let end = idx + ch.len_utf8();
                if let Some(slice) = text.get(start..end).map(str::trim) {
                    if !slice.is_empty() {
                        sentences.push(slice);
                    }
                }
                start = end;
                continue;
            }

            if matches!(ch, '。' | '！' | '？' | '!' | '?') {
                let mut end = idx + ch.len_utf8();
                while let Some(&(next_idx, next_ch)) = iter.peek() {
                    if matches!(
                        next_ch,
                        '。' | '！' | '？' | '!' | '?' | '.' | '~' | '～' | '〜'
                    ) {
                        end = next_idx + next_ch.len_utf8();
                        iter.next();
                    } else {
                        break;
                    }
                }
                if let Some(slice) = text.get(start..end).map(str::trim) {
                    if !slice.is_empty() {
                        sentences.push(slice);
                    }
                }
                start = end;
            }
        }

        if let Some(tail) = text.get(start..).map(str::trim) {
            if !tail.is_empty() {
                sentences.push(tail);
            }
        }

        sentences
    }

    fn ascii_question_punct(c: char) -> char {
        match c {
            '\u{FF1F}' => '?',
            '\u{FF01}' => '!',
            '\u{3002}' => '.',
            '\u{FF5E}' | '\u{301C}' => '~',
            other => other,
        }
    }

    fn is_closing_quote_or_bracket(ch: char) -> bool {
        matches!(
            ch,
            '"' | '\''
                | ')'
                | ']'
                | '}'
                | '）'
                | '］'
                | '｝'
                | '」'
                | '』'
                | '】'
                | '〉'
                | '》'
                | '〕'
                | '\u{201D}'
                | '\u{2019}'
        )
    }

    /// Detects the Piper-Plus end-of-sentence marker from the sentence's trailing punctuation.
    pub(crate) fn get_question_type(text: &str) -> &'static str {
        let stripped =
            text.trim_end_matches(|c: char| c.is_whitespace() || is_closing_quote_or_bracket(c));
        let mut marks: Vec<char> = stripped.chars().map(ascii_question_punct).collect();
        marks.dedup();
        let mut rev = marks.into_iter().rev();
        match (rev.next(), rev.next()) {
            (Some('!'), Some('?')) | (Some('?'), Some('!')) => "?!",
            (Some('.'), Some('?')) | (Some('?'), Some('.')) => "?.",
            (Some('~'), Some('?')) | (Some('?'), Some('~')) => "?~",
            (Some('?'), _) => "?",
            _ => "$",
        }
    }

    /// Replaces moraic nasal `"N"` with place-assimilated variants (`N_m`, `N_n`, `N_ng`,
    /// `N_uvular`), skipping inline prosody and pause markers on lookahead.
    pub(crate) fn apply_n_phoneme_rules(tokens: &mut [String]) {
        let replacements: Vec<(usize, &'static str)> = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.as_str() == "N")
            .map(|(i, _)| {
                let next_phoneme = tokens.get(i + 1..).and_then(|rest| {
                    rest.iter()
                        .find(|t| !SKIP_TOKENS.contains(&t.as_str()))
                        .map(String::as_str)
                });
                let variant = match next_phoneme {
                    None => "N_uvular",
                    Some(ph) if BILABIAL.contains(&ph) => "N_m",
                    Some(ph) if ALVEOLAR.contains(&ph) => "N_n",
                    Some(ph) if VELAR.contains(&ph) => "N_ng",
                    Some(_) => "N_uvular",
                };
                (i, variant)
            })
            .collect();

        for (idx, variant) in replacements {
            if let Some(slot) = tokens.get_mut(idx) {
                *slot = variant.to_string();
            }
        }
    }

    pub(crate) fn parse_phoneme(label: &str) -> Option<&str> {
        let (_, after_dash) = label.split_once('-')?;
        let (phoneme, _) = after_dash.split_once('+')?;
        (!phoneme.is_empty()).then_some(phoneme)
    }

    pub(crate) fn parse_accent_triplet(label: &str) -> Option<(i64, i64, i64)> {
        let (_, after_a) = label.split_once("/A:")?;
        let (a_section, _) = after_a.split_once('/')?;
        let (a1_str, rest) = a_section.split_once('+')?;
        let (a2_str, a3_str) = rest.split_once('+')?;
        let a1 = a1_str.parse::<i64>().ok()?;
        let a2 = a2_str.parse::<i64>().ok()?;
        let a3 = a3_str.parse::<i64>().ok()?;
        Some((a1, a2, a3))
    }

    fn parse_a2(label: &str) -> Option<i64> {
        parse_accent_triplet(label).map(|(_, a2, _)| a2)
    }

    fn push_accent_markers(
        tokens: &mut Vec<String>,
        prosody: &mut Vec<[i64; 3]>,
        (a1, a2, a3): (i64, i64, i64),
        a2_next: i64,
    ) {
        for (cond, mark) in [
            (a1 == 0 && a2_next == a2 + 1, "]"),
            (a2 == a3 && a2_next == 1, "#"),
            (a2 == 1 && a2_next == 2, "["),
        ] {
            if cond {
                tokens.push(mark.to_string());
                prosody.push([0, 0, 0]);
            }
        }
    }

    fn push_spoken_label(
        tokens: &mut Vec<String>,
        prosody: &mut Vec<[i64; 3]>,
        phoneme: &str,
        label: &str,
        next_label: Option<&String>,
    ) {
        tokens.push(phoneme.to_string());
        if let Some((a1, a2, a3)) = parse_accent_triplet(label) {
            prosody.push([a1, a2, a3]);
            let a2_next = next_label.and_then(|next| parse_a2(next)).unwrap_or(-1);
            push_accent_markers(tokens, prosody, (a1, a2, a3), a2_next);
        } else {
            prosody.push([0, 0, 0]);
        }
    }

    fn map_tokens_to_chars(
        tokens: Vec<String>,
        prosody: Vec<[i64; 3]>,
    ) -> (Vec<char>, Vec<[i64; 3]>) {
        let mut out_chars = Vec::with_capacity(tokens.len());
        let mut out_prosody = Vec::with_capacity(prosody.len());
        for (token, feat) in tokens.into_iter().zip(prosody) {
            let single_char = token_to_pua(&token).or_else(|| {
                let mut chars = token.chars();
                match (chars.next(), chars.next()) {
                    (Some(ch), None) if !ch.is_control() => Some(ch),
                    _ => None,
                }
            });
            if let Some(ch) = single_char {
                out_chars.push(ch);
                out_prosody.push(feat);
            }
        }
        (out_chars, out_prosody)
    }

    /// Converts OpenJTalk fullcontext labels into PUA-mapped single-char token strings and
    /// aligned `[a1, a2, a3]` prosody features using the Kurihara method.
    ///
    /// Returns `None` when `label_strings` contains no spoken phonemes (only `sil` / `pau`).
    pub(crate) fn labels_to_tokens_with_prosody(
        label_strings: &[String],
        text: &str,
    ) -> Option<(Vec<char>, Vec<[i64; 3]>)> {
        let mut tokens: Vec<String> = Vec::with_capacity(label_strings.len() + 4);
        let mut prosody: Vec<[i64; 3]> = Vec::with_capacity(label_strings.len() + 4);
        let mut has_spoken_phoneme = false;

        for (idx, label) in label_strings.iter().enumerate() {
            let Some(phoneme) = parse_phoneme(label) else {
                continue;
            };
            match phoneme {
                "sil" if idx == 0 => {
                    tokens.push("^".to_string());
                    prosody.push([0, 0, 0]);
                }
                "sil" if idx + 1 == label_strings.len() => {
                    tokens.push(get_question_type(text).to_string());
                    prosody.push([0, 0, 0]);
                }
                "sil" => {}
                "pau" => {
                    tokens.push("_".to_string());
                    prosody.push([0, 0, 0]);
                }
                _ => {
                    has_spoken_phoneme = true;
                    push_spoken_label(
                        &mut tokens,
                        &mut prosody,
                        phoneme,
                        label,
                        label_strings.get(idx + 1),
                    );
                }
            }
        }

        if !has_spoken_phoneme {
            return None;
        }
        apply_n_phoneme_rules(&mut tokens);
        Some(map_tokens_to_chars(tokens, prosody))
    }

    /// Resolves a PUA-mapped OpenJTalk character against `phoneme_id_map` via the shared
    /// [`crate::config::resolve_openjtalk_symbol`] fallback table.
    pub(crate) fn resolve_char_for_vocab(
        ch: char,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> Option<char> {
        if phoneme_id_map.is_empty() {
            return Some(ch);
        }
        crate::config::resolve_openjtalk_symbol(phoneme_id_map, ch).map(|(resolved, _)| resolved)
    }

    /// Accent markers a voice may omit from its `phoneme_id_map`.
    const OPTIONAL_MARKS: [char; 3] = ['[', ']', '#'];

    fn unmapped_phoneme(ch: char) -> DengjenError {
        DengjenError::PhonemizationError(format!(
            "Voice `phoneme_id_map` has no entry for phoneme `{ch}` (U+{:04X})",
            u32::from(ch)
        ))
    }

    /// Returns `Ok(None)` when the labels hold no spoken phoneme, and an error when the voice
    /// cannot encode a phoneme that is not an optional accent marker.
    pub(crate) fn labels_to_sentence_for_vocab(
        label_strings: &[String],
        text: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> DengjenResult<Option<(String, Vec<[i64; 3]>)>> {
        let Some((chars, prosody)) = labels_to_tokens_with_prosody(label_strings, text) else {
            return Ok(None);
        };
        let mut sentence = String::with_capacity(chars.len() * 3);
        let mut kept_prosody = Vec::with_capacity(prosody.len());

        for (ch, feat) in chars.into_iter().zip(prosody) {
            match resolve_char_for_vocab(ch, phoneme_id_map) {
                Some(resolved) => {
                    sentence.push(resolved);
                    kept_prosody.push(feat);
                }
                None if OPTIONAL_MARKS.contains(&ch) => {}
                None => return Err(unmapped_phoneme(ch)),
            }
        }

        Ok((!sentence.is_empty()).then_some((sentence, kept_prosody)))
    }

    /// Rejects text that holds words but produced no sentence, which would synthesize silence.
    pub(crate) fn require_spoken_sentence(
        text: &str,
        sentences: Vec<String>,
    ) -> DengjenResult<Vec<String>> {
        if sentences.is_empty() && text.chars().any(char::is_alphanumeric) {
            return Err(DengjenError::PhonemizationError(
                "OpenJTalk produced no phonemes for the input text".to_string(),
            ));
        }
        Ok(sentences)
    }
}

#[cfg(feature = "japanese")]
mod enabled {
    use super::format_sentence_output;
    use super::kurihara::{
        get_question_type, labels_to_sentence_for_vocab, normalize_numbers_and_currency,
        require_spoken_sentence, split_sentences, strip_control_chars,
    };
    use crate::config::{ModelConfig, PhonemeType};
    use dengjen_tts_core::japanese::{
        catch_phonemization, unset_dictionary_message, JapaneseTokenizer,
    };
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::collections::HashMap;
    use std::path::Path;

    pub(super) const SUBJECT: &str = "Japanese OpenJTalk voices";

    fn strip_boundary_markers(sentence: &str, prosody: Vec<[i64; 3]>) -> Vec<(String, [i64; 3])> {
        let chars: Vec<char> = sentence.chars().collect();
        let drop_head = usize::from(chars.first() == Some(&'^'));
        let has_tail_eos = chars.len() > drop_head
            && chars
                .last()
                .is_some_and(|&c| matches!(c, '$' | '?' | '\u{E016}' | '\u{E017}' | '\u{E018}'));
        let keep_len = chars
            .len()
            .saturating_sub(drop_head)
            .saturating_sub(usize::from(has_tail_eos));
        chars
            .into_iter()
            .zip(prosody)
            .skip(drop_head)
            .take(keep_len)
            .map(|(ch, feat)| (ch.to_string(), feat))
            .collect()
    }

    #[derive(Default)]
    enum DictionaryState {
        Loaded(Box<JapaneseTokenizer>),
        #[default]
        Unset,
    }

    #[derive(Default)]
    pub(crate) struct Openjtalk {
        dict: DictionaryState,
        records_prosody: bool,
    }

    pub(super) fn voice_routes_to_japanese(config: &ModelConfig) -> DengjenResult<bool> {
        match config.effective_phoneme_type() {
            PhonemeType::Openjtalk => Ok(true),
            PhonemeType::Multilingual => {
                let (_, available) =
                    crate::config::resolve_multilingual_available_languages(config)?;
                Ok(available.contains(&crate::config::MultilingualLanguage::Ja))
            }
            _ => Ok(false),
        }
    }

    impl Openjtalk {
        pub(crate) fn load(
            config: &ModelConfig,
            _config_path: &Path,
            records_prosody: bool,
        ) -> DengjenResult<Self> {
            Self::load_with(config, records_prosody, || {
                JapaneseTokenizer::from_env(SUBJECT)
            })
        }

        pub(super) fn load_with<F>(
            config: &ModelConfig,
            records_prosody: bool,
            load_dict: F,
        ) -> DengjenResult<Self>
        where
            F: FnOnce() -> DengjenResult<Option<JapaneseTokenizer>>,
        {
            if !voice_routes_to_japanese(config)? {
                return Ok(Self::default());
            }
            let dict = match load_dict()? {
                None => DictionaryState::Unset,
                Some(tokenizer) => DictionaryState::Loaded(Box::new(tokenizer)),
            };
            Ok(Self {
                dict,
                records_prosody,
            })
        }

        pub(crate) fn phonemize(
            &self,
            text: &str,
            phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<Phonemes> {
            let DictionaryState::Loaded(tokenizer) = &self.dict else {
                return Err(DengjenError::PhonemizationError(unset_dictionary_message(
                    SUBJECT,
                )));
            };
            let cleaned = strip_control_chars(text);
            let mut sentences = Vec::new();
            for part in split_sentences(&cleaned) {
                sentences.extend(self.phonemize_sentence(tokenizer, part, phoneme_id_map)?);
            }
            Ok(require_spoken_sentence(&cleaned, sentences)?.into())
        }

        pub(crate) fn phonemize_segment(
            &self,
            segment: &str,
            phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<super::SegmentPhonemes> {
            let DictionaryState::Loaded(tokenizer) = &self.dict else {
                return Err(DengjenError::PhonemizationError(unset_dictionary_message(
                    SUBJECT,
                )));
            };
            let normalized = normalize_numbers_and_currency(segment);
            let spoken = catch_phonemization(|| {
                let labels = tokenizer.extract_fullcontext(&normalized)?;
                labels_to_sentence_for_vocab(&labels, segment, phoneme_id_map)
            })?;
            let eos_marker = get_question_type(segment);
            let Some((sentence, prosody)) = spoken else {
                return Ok((Vec::new(), eos_marker));
            };
            Ok((strip_boundary_markers(&sentence, prosody), eos_marker))
        }

        fn phonemize_sentence(
            &self,
            tokenizer: &JapaneseTokenizer,
            part: &str,
            phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<Option<String>> {
            let normalized = normalize_numbers_and_currency(part);
            let spoken = catch_phonemization(|| {
                let labels = tokenizer.extract_fullcontext(&normalized)?;
                labels_to_sentence_for_vocab(&labels, part, phoneme_id_map)
            })?;
            if spoken.is_none() && part.chars().any(char::is_alphanumeric) {
                let chars = part.chars().count();
                tracing::warn!(chars, "skipping a sentence that produced no phonemes");
            }
            Ok(spoken.map(|(sentence, prosody)| {
                format_sentence_output(sentence, &prosody, self.records_prosody)
            }))
        }
    }
}

#[cfg(not(feature = "japanese"))]
mod disabled {
    use crate::config::ModelConfig;
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::collections::HashMap;
    use std::path::Path;

    #[derive(Default)]
    pub(crate) struct Openjtalk;

    impl Openjtalk {
        pub(crate) fn load(
            _config: &ModelConfig,
            _config_path: &Path,
            _records_prosody: bool,
        ) -> DengjenResult<Self> {
            Ok(Self)
        }

        pub(crate) fn phonemize(
            &self,
            _text: &str,
            _phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<Phonemes> {
            Err(DengjenError::PhonemizationError(
                "Phonemization for phoneme_type `Openjtalk` requires the `japanese` feature"
                    .to_string(),
            ))
        }

        pub(crate) fn phonemize_segment(
            &self,
            _segment: &str,
            _phoneme_id_map: &HashMap<String, Vec<i64>>,
        ) -> DengjenResult<super::SegmentPhonemes> {
            Err(DengjenError::PhonemizationError(
                "Japanese phonemization for phoneme_type `Multilingual` requires the `japanese` feature"
                    .to_string(),
            ))
        }
    }
}

#[cfg(not(feature = "japanese"))]
pub(super) use disabled::Openjtalk;
#[cfg(feature = "japanese")]
pub(super) use enabled::Openjtalk;

#[cfg(test)]
mod tests {
    use super::kurihara::*;
    use super::*;
    use std::collections::HashMap;

    fn v1_11_vocab() -> HashMap<String, Vec<i64>> {
        [
            "_", "^", "$", "?", "\u{E016}", "\u{E017}", "\u{E018}", "#", "[", "]", "a", "i", "u",
            "e", "o", "A", "I", "U", "E", "O", "\u{E000}", "\u{E001}", "\u{E002}", "\u{E003}",
            "\u{E004}", "N", "\u{E019}", "\u{E01A}", "\u{E01B}", "\u{E01C}", "\u{E005}", "q", "k",
            "\u{E006}", "\u{E007}", "g", "\u{E008}", "\u{E009}", "t", "\u{E00A}", "d", "\u{E00B}",
            "p", "\u{E00C}", "b", "\u{E00D}", "\u{E00E}", "\u{E00F}", "s", "\u{E010}", "z", "j",
            "\u{E011}", "f", "h", "\u{E012}", "v", "n", "\u{E013}", "m", "\u{E014}", "r",
            "\u{E015}", "w", "y",
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, sym)| (sym.to_string(), vec![idx as i64]))
        .collect()
    }

    fn css10_ja_v1_0_vocab() -> HashMap<String, Vec<i64>> {
        // 53-symbol legacy OpenJTalk vocabulary: no U+E016..=U+E01C and no uppercase A/I/U/E/O.
        [
            "_", "^", "$", "?", "#", "[", "]", "a", "i", "u", "e", "o", "\u{E000}", "\u{E001}",
            "\u{E002}", "\u{E003}", "\u{E004}", "N", "\u{E005}", "q", "k", "\u{E006}", "\u{E007}",
            "g", "\u{E008}", "\u{E009}", "t", "\u{E00A}", "d", "\u{E00B}", "p", "\u{E00C}", "b",
            "\u{E00D}", "\u{E00E}", "\u{E00F}", "s", "\u{E010}", "z", "j", "\u{E011}", "f", "h",
            "\u{E012}", "v", "n", "\u{E013}", "m", "\u{E014}", "r", "\u{E015}", "w", "y",
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, sym)| (sym.to_string(), vec![idx as i64]))
        .collect()
    }

    #[test]
    fn question_type_distinguishes_declarative_and_four_question_endings() {
        assert_eq!(get_question_type("こんにちは。"), "$");
        assert_eq!(get_question_type("何もない"), "$");
        assert_eq!(get_question_type("本当?"), "?");
        assert_eq!(get_question_type("本当？"), "?");
        assert_eq!(get_question_type("本当?!"), "?!");
        assert_eq!(get_question_type("本当！？"), "?!");
        assert_eq!(get_question_type("本当？！"), "?!");
        assert_eq!(get_question_type("本当？!"), "?!");
        assert_eq!(get_question_type("本当!？"), "?!");
        assert_eq!(get_question_type("そう?."), "?.");
        assert_eq!(get_question_type("そう。？"), "?.");
        assert_eq!(get_question_type("そう？。"), "?.");
        assert_eq!(get_question_type("そう？."), "?.");
        assert_eq!(get_question_type("行くよね?~"), "?~");
        assert_eq!(get_question_type("行くよね～？"), "?~");
        assert_eq!(get_question_type("行くよね？～"), "?~");
        assert_eq!(get_question_type("行くよね？~"), "?~");
    }

    #[test]
    fn question_type_ignores_repeated_trailing_marks() {
        assert_eq!(get_question_type("本当？！！"), "?!");
        assert_eq!(get_question_type("本当！！？？"), "?!");
        assert_eq!(get_question_type("そう？。。"), "?.");
        assert_eq!(get_question_type("行くよね？～～"), "?~");
        assert_eq!(get_question_type("すごい！！"), "$");
    }

    #[test]
    fn split_sentences_keeps_compound_question_endings_attached() {
        let cleaned = strip_control_chars("はい。\0本当？！そう？。\n行くよね？～うん");
        assert_eq!(
            split_sentences(&cleaned),
            vec!["はい。", "本当？！", "そう？。", "行くよね？～", "うん"]
        );
        assert!(split_sentences("  \n\t  ").is_empty());
    }

    #[test]
    fn n_phoneme_rules_classify_bilabial_alveolar_velar_and_uvular_contexts() {
        let mut tokens: Vec<String> = [
            "^", "s", "a", "N", "p", "o", "#", "a", "N", "n", "a", "i", "#", "g", "i", "N", "[",
            "k", "o", "o", "#", "h", "o", "N", "$",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        apply_n_phoneme_rules(&mut tokens);
        assert_eq!(tokens[3], "N_m");
        assert_eq!(tokens[8], "N_n");
        assert_eq!(tokens[15], "N_ng");
        assert_eq!(tokens[23], "N_uvular");
    }

    #[test]
    fn all_twenty_nine_japanese_pua_entries_match_piper_plus_contract() {
        let expected = [
            ("a:", '\u{E000}'),
            ("i:", '\u{E001}'),
            ("u:", '\u{E002}'),
            ("e:", '\u{E003}'),
            ("o:", '\u{E004}'),
            ("cl", '\u{E005}'),
            ("ky", '\u{E006}'),
            ("kw", '\u{E007}'),
            ("gy", '\u{E008}'),
            ("gw", '\u{E009}'),
            ("ty", '\u{E00A}'),
            ("dy", '\u{E00B}'),
            ("py", '\u{E00C}'),
            ("by", '\u{E00D}'),
            ("ch", '\u{E00E}'),
            ("ts", '\u{E00F}'),
            ("sh", '\u{E010}'),
            ("zy", '\u{E011}'),
            ("hy", '\u{E012}'),
            ("ny", '\u{E013}'),
            ("my", '\u{E014}'),
            ("ry", '\u{E015}'),
            ("?!", '\u{E016}'),
            ("?.", '\u{E017}'),
            ("?~", '\u{E018}'),
            ("N_m", '\u{E019}'),
            ("N_n", '\u{E01A}'),
            ("N_ng", '\u{E01B}'),
            ("N_uvular", '\u{E01C}'),
        ];
        for (token, pua) in expected {
            assert_eq!(token_to_pua(token), Some(pua), "token {token}");
        }
        assert_eq!(token_to_pua("fw"), None);
    }

    #[test]
    fn kurihara_labels_emit_accent_marks_pau_pua_and_aligned_prosody() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-k+xx=xx/A:-1+1+2/B:xx".to_string(),
            "xx^xx-o+xx=xx/A:0+2+2/B:xx".to_string(),
            "xx^xx-pau+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-N+xx=xx/A:0+1+2/B:xx".to_string(),
            "xx^xx-ky+xx=xx/A:1+2+2/B:xx".to_string(),
            "xx^xx-U+xx=xx/A:1+2+2/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];

        let vocab_v111 = v1_11_vocab();
        let (sentence_v111, prosody_v111) =
            labels_to_sentence_for_vocab(&labels, "テスト？！", &vocab_v111)
                .unwrap()
                .unwrap();
        let ids_v111 = crate::config::encode_openjtalk(&vocab_v111, &sentence_v111, 1, 2);
        assert_eq!(ids_v111.len(), prosody_v111.len());
        assert!(sentence_v111.starts_with('^'));
        assert!(sentence_v111.ends_with('\u{E016}'));
        assert!(sentence_v111.contains('['));
        assert!(sentence_v111.contains(']'));
        assert!(sentence_v111.contains('_'));
        assert!(sentence_v111.contains('\u{E01B}')); // N_ng before ky
        assert!(sentence_v111.contains('\u{E006}')); // ky
        assert!(sentence_v111.contains('U'));
        assert_eq!(prosody_v111[0], [0, 0, 0]); // ^
        assert_eq!(prosody_v111[1], [-1, 1, 2]); // k

        // On legacy 53-symbol css10_ja: N_ng -> N, U -> u, ?! -> ?
        let vocab_v10 = css10_ja_v1_0_vocab();
        let (sentence_v10, prosody_v10) =
            labels_to_sentence_for_vocab(&labels, "テスト？！", &vocab_v10)
                .unwrap()
                .unwrap();
        let ids_v10 = crate::config::encode_openjtalk(&vocab_v10, &sentence_v10, 1, 2);
        assert_eq!(ids_v10.len(), prosody_v10.len());
        assert!(sentence_v10.ends_with('?'));
        assert!(sentence_v10.contains('N'));
        assert!(!sentence_v10.contains('\u{E01B}'));
        assert!(sentence_v10.contains('u'));
        assert!(!sentence_v10.contains('U'));
    }

    #[test]
    fn silence_only_labels_produce_no_sentence() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-pau+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];
        assert!(labels_to_tokens_with_prosody(&labels, "。").is_none());
    }

    #[test]
    fn inline_prosody_preserves_occurrence_identity_for_out_of_order_abandoned_and_long_batches() {
        let vocab = v1_11_vocab();
        let rows_a = vec![[0, 0, 0], [0, 1, 2], [1, 2, 2], [1, 2, 2], [0, 0, 0]];
        let rows_b = vec![[0, 0, 0], [-1, 1, 2], [0, 2, 2], [0, 2, 2], [0, 0, 0]];
        let occ_a = format_sentence_output("^hasi$".to_string(), &rows_a, true);
        let occ_b = format_sentence_output("^hasi$".to_string(), &rows_b, true);

        // Out-of-order synthesis: consuming B before A still yields B's prosody, then A's.
        let (clean_b, parsed_b) = split_inline_prosody(&occ_b);
        assert_eq!(clean_b, "^hasi$");
        assert_eq!(parsed_b.unwrap(), Some(rows_b.clone()));
        let (clean_a, parsed_a) = split_inline_prosody(&occ_a);
        assert_eq!(clean_a, "^hasi$");
        assert_eq!(parsed_a.unwrap(), Some(rows_a.clone()));
        assert_eq!(
            crate::config::encode_openjtalk(&vocab, &occ_a, 1, 2),
            crate::config::encode_openjtalk(&vocab, &occ_b, 1, 2)
        );

        // Abandoned occurrence: dropping/ignoring the first same-key occurrence does not affect the second.
        let abandoned = format_sentence_output("^hasi$".to_string(), &rows_a, true);
        let kept = format_sentence_output("^hasi$".to_string(), &rows_b, true);
        drop(abandoned);
        assert_eq!(split_inline_prosody(&kept).1.unwrap(), Some(rows_b.clone()));
        // Repeated replay of the same occurrence remains deterministic.
        assert_eq!(split_inline_prosody(&kept).1.unwrap(), Some(rows_b));

        // Long multi-hundred-sentence batches carry each occurrence's prosody without eviction.
        let batch: Vec<String> = (0..200)
            .map(|i| {
                format_sentence_output("^ka$".to_string(), &[[0, 0, 0], [i, 1, 2], [0, 0, 0]], true)
            })
            .collect();
        for (i, item) in batch.iter().enumerate().rev() {
            let (clean, parsed) = split_inline_prosody(item);
            assert_eq!(clean, "^ka$");
            assert_eq!(
                parsed.unwrap(),
                Some(vec![[0, 0, 0], [i as i64, 1, 2], [0, 0, 0]])
            );
        }

        // Voices without `prosody_features` emit plain phoneme strings without a trailer.
        let plain = format_sentence_output("^hasi$".to_string(), &rows_a, false);
        assert_eq!(plain, "^hasi$");
        let (plain_clean, plain_rows) = split_inline_prosody(&plain);
        assert_eq!(plain_clean, "^hasi$");
        assert_eq!(plain_rows.unwrap(), None);

        // Malformed inline trailers return a PhonemizationError rather than silently dropping pitch accent.
        for bad in [
            "^hasi$\t",
            "^hasi$\t0,1",
            "^hasi$\t0,1,2,3",
            "^hasi$\tx,1,2",
        ] {
            let (clean, err) = split_inline_prosody(bad);
            assert_eq!(clean, "^hasi$");
            assert!(
                matches!(err, Err(DengjenError::PhonemizationError(_))),
                "expected PhonemizationError for `{bad}`"
            );
        }
    }

    #[test]
    fn normalize_numbers_and_currency_preserves_signs_decimals_leading_zeros_and_units() {
        assert_eq!(normalize_numbers_and_currency("-12.5"), "マイナス12.5");
        assert_eq!(normalize_numbers_and_currency("+3.5"), "プラス3.5");
        assert_eq!(
            normalize_numbers_and_currency("気温は-12.5度"),
            "気温はマイナス12.5度"
        );
        assert_eq!(
            normalize_numbers_and_currency("3時は-5度"),
            "3時はマイナス5度"
        );
        assert_eq!(
            normalize_numbers_and_currency("前年比-3.2%"),
            "前年比マイナス3.2%"
        );
        assert_eq!(
            normalize_numbers_and_currency("2023年比-3.2%"),
            "2023年比マイナス3.2%"
        );
        assert_eq!(
            normalize_numbers_and_currency("第3四半期-5%"),
            "第3四半期マイナス5%"
        );
        assert_eq!(
            normalize_numbers_and_currency("約-100円"),
            "約マイナス100円"
        );
        assert_eq!(
            normalize_numbers_and_currency("3テスト-5"),
            "3テストマイナス5"
        );
        assert_eq!(normalize_numbers_and_currency("012"), "012");
        assert_eq!(normalize_numbers_and_currency("¥100"), "100円");
        assert_eq!(normalize_numbers_and_currency("￥1,200"), "1,200円");
        assert_eq!(normalize_numbers_and_currency("¥100円"), "100円");
        assert_eq!(normalize_numbers_and_currency("¥100万"), "100万円");
        assert_eq!(normalize_numbers_and_currency("$5億"), "5億ドル");
        assert_eq!(normalize_numbers_and_currency("￥3億円"), "3億円");
        assert_eq!(normalize_numbers_and_currency("¥2兆"), "2兆円");
        assert_eq!(normalize_numbers_and_currency("¥1億5000万"), "1億5000万円");
        assert_eq!(normalize_numbers_and_currency("-¥100"), "マイナス100円");
        assert_eq!(normalize_numbers_and_currency("-¥100万"), "マイナス100万円");
        assert_eq!(normalize_numbers_and_currency("¥-100"), "マイナス100円");
        assert_eq!(normalize_numbers_and_currency("$12.5"), "12.5ドル");
        assert_eq!(normalize_numbers_and_currency("€50"), "50ユーロ");
        assert_eq!(normalize_numbers_and_currency("£20"), "20ポンド");
        assert_eq!(normalize_numbers_and_currency("2026-12-07"), "2026-12-07");
        assert_eq!(normalize_numbers_and_currency("3時－5時"), "3時－5時");
        assert_eq!(normalize_numbers_and_currency("1時間-2時間"), "1時間-2時間");
        assert_eq!(normalize_numbers_and_currency("2週間-3週間"), "2週間-3週間");
        assert_eq!(normalize_numbers_and_currency("1か月-3か月"), "1か月-3か月");
        assert_eq!(normalize_numbers_and_currency("2ヶ所-3ヶ所"), "2ヶ所-3ヶ所");
        assert_eq!(normalize_numbers_and_currency("10円-20円"), "10円-20円");
        assert_eq!(normalize_numbers_and_currency("¥10-¥20"), "10円-20円");
        assert_eq!(
            normalize_numbers_and_currency("100ドル-200ドル"),
            "100ドル-200ドル"
        );
        assert_eq!(
            normalize_numbers_and_currency("1ページ-5ページ"),
            "1ページ-5ページ"
        );
        assert_eq!(normalize_numbers_and_currency("10%-20%"), "10%-20%");
        assert_eq!(normalize_numbers_and_currency("三時－五時"), "三時－五時");
        assert_eq!(normalize_numbers_and_currency("A-1"), "A-1");
        assert_eq!(normalize_numbers_and_currency("Ａ－１"), "Ａ－１");
        assert_eq!(normalize_numbers_and_currency("ＪＲ－１"), "ＪＲ－１");
        assert_eq!(normalize_numbers_and_currency("ａ－１"), "ａ－１");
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

    #[test]
    fn wave_dash_questions_split_and_classify_like_the_fullwidth_tilde() {
        assert_eq!(get_question_type("行くよね？〜"), "?~");
        assert_eq!(get_question_type("行くよね〜？"), "?~");
        assert_eq!(
            split_sentences("行くよね？〜うん"),
            vec!["行くよね？〜", "うん"]
        );
    }

    #[test]
    fn a_phoneme_missing_from_the_voice_map_is_an_error_naming_it() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-k+xx=xx/A:-1+1+2/B:xx".to_string(),
            "xx^xx-o+xx=xx/A:0+2+2/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];
        let mut vocab = v1_11_vocab();
        vocab.remove("k");
        let message = match labels_to_sentence_for_vocab(&labels, "こ", &vocab) {
            Err(DengjenError::PhonemizationError(message)) => message,
            other => panic!("expected PhonemizationError, got {other:?}"),
        };
        assert!(message.contains("`k`"), "{message}");
    }

    #[test]
    fn accent_marks_missing_from_the_voice_map_are_dropped_with_their_prosody() {
        let labels = vec![
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
            "xx^xx-k+xx=xx/A:0+1+2/B:xx".to_string(),
            "xx^xx-o+xx=xx/A:1+2+2/B:xx".to_string(),
            "xx^xx-sil+xx=xx/A:xx+xx+xx/B:xx".to_string(),
        ];
        let mut vocab = v1_11_vocab();
        for mark in ["[", "]", "#"] {
            vocab.remove(mark);
        }
        let (sentence, prosody) = labels_to_sentence_for_vocab(&labels, "こ", &vocab)
            .unwrap()
            .unwrap();
        assert_eq!(sentence, "^ko$");
        assert_eq!(prosody.len(), 4);
    }

    #[test]
    fn text_with_words_that_yields_no_phonemes_is_an_error_but_punctuation_is_not() {
        assert!(matches!(
            require_spoken_sentence("こんにちは", Vec::new()),
            Err(DengjenError::PhonemizationError(_))
        ));
        assert!(require_spoken_sentence("。！", Vec::new())
            .unwrap()
            .is_empty());
    }

    #[cfg(feature = "japanese")]
    #[test]
    fn invalid_japanese_dictionary_paths_name_the_env_variable() {
        use dengjen_tts_core::japanese::{JapaneseTokenizer, JAPANESE_DICT_ENV};

        let missing = JapaneseTokenizer::from_env_value(
            Some("/nonexistent/ja-dict".into()),
            enabled::SUBJECT,
        )
        .err()
        .map(|e| e.to_string());
        assert!(missing
            .is_some_and(|m| m.contains(JAPANESE_DICT_ENV) && m.contains("/nonexistent/ja-dict")));

        let empty_dir = std::env::temp_dir().join(format!(
            "dengjen_piper_ja_dict_empty_dir_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&empty_dir).unwrap();
        let err =
            JapaneseTokenizer::from_env_value(Some(empty_dir.clone().into()), enabled::SUBJECT)
                .err()
                .map(|e| e.to_string());
        std::fs::remove_dir(&empty_dir).ok();
        assert!(err.is_some_and(|m| m.contains(JAPANESE_DICT_ENV)));
    }

    #[cfg(feature = "japanese")]
    #[test]
    fn real_dictionary_phonemizes_through_production_openjtalk_engine() {
        use crate::config::{ModelConfig, PhonemeType};
        use dengjen_tts_core::japanese::JAPANESE_DICT_ENV;
        use std::path::Path;

        if std::env::var_os(JAPANESE_DICT_ENV).is_none() {
            eprintln!("skipping: {JAPANESE_DICT_ENV} is not set");
            return;
        }
        let vocab = v1_11_vocab();
        let config = ModelConfig {
            phoneme_type: Some(PhonemeType::Openjtalk),
            phoneme_id_map: vocab.clone(),
            ..Default::default()
        };
        let plain_engine = Openjtalk::load(&config, Path::new("model.onnx.json"), false)
            .expect("DENGJEN_JA_DICT_DIR is set but Openjtalk::load failed");
        let prosody_engine = Openjtalk::load(&config, Path::new("model.onnx.json"), true)
            .expect("DENGJEN_JA_DICT_DIR is set but Openjtalk::load(records_prosody) failed");

        let strip_marks = |s: &str| -> String {
            s.chars()
                .filter(|&c| !matches!(c, '^' | '$' | '[' | ']' | '#' | '_'))
                .collect()
        };

        let neg_dec = plain_engine
            .phonemize("-12.5", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(!neg_dec.contains('\t'));
        assert!(
            strip_marks(&neg_dec).starts_with("mainas"),
            "expected minus reading in `-12.5`, got: {neg_dec}"
        );
        assert!(
            strip_marks(&neg_dec).contains("te\u{E01B}go"),
            "expected decimal point reading `てんご` in `-12.5`, got: {neg_dec}"
        );

        let leading_zero = plain_engine
            .phonemize("012", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(
            strip_marks(&leading_zero).starts_with("zero"),
            "expected leading-zero reading in `012`, got: {leading_zero}"
        );

        let yen_man = plain_engine
            .phonemize("¥100万", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(
            strip_marks(&yen_man).contains("\u{E012}akuma\u{E01C}e\u{E01C}"),
            "expected `ひゃくまんえん` reading in `¥100万`, got: {yen_man}"
        );

        let range = plain_engine
            .phonemize("3時－5時", &vocab)
            .unwrap()
            .to_vec()
            .concat();
        assert!(
            !strip_marks(&range).contains("mainas"),
            "expected range `3時－5時` not to contain `マイナス`, got: {range}"
        );

        let tagged = prosody_engine
            .phonemize("こんにちは。", &vocab)
            .unwrap()
            .to_vec();
        assert_eq!(tagged.len(), 1);
        let (clean, rows) = split_inline_prosody(&tagged[0]);
        let rows = rows
            .unwrap()
            .expect("records_prosody=true should attach inline prosody rows");
        let ids = crate::config::encode_openjtalk(&vocab, &tagged[0], 1, 2);
        assert_eq!(clean.chars().count(), rows.len());
        assert_eq!(ids.len(), rows.len());
    }

    #[test]
    fn get_question_type_preserves_question_markers_before_closing_quotes_and_brackets() {
        assert_eq!(get_question_type("「元気？」"), "?");
        assert_eq!(get_question_type("「本当？！」"), "?!");
        assert_eq!(get_question_type("（そう？。）"), "?.");
        assert_eq!(get_question_type("『えっ？～』"), "?~");
        assert_eq!(get_question_type("「元気。」"), "$");
    }

    #[cfg(feature = "japanese")]
    #[test]
    fn openjtalk_skips_dictionary_loading_for_non_japanese_multilingual_voices() {
        let en_only: crate::config::ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language_id_map": {"en": 1},
                "piper_plus": {"language_id": 1},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        )
        .unwrap();
        assert!(enabled::Openjtalk::load_with(&en_only, false, || {
            Err(DengjenError::FailedToLoadResource("missing dict".into()))
        })
        .is_ok());

        let ja_capable: crate::config::ModelConfig = serde_json::from_str(
            r#"{
                "audio": {"sample_rate": 22050, "quality": "medium"},
                "inference": {"noise_scale": 0.667, "length_scale": 1.0, "noise_w": 0.8},
                "phoneme_type": "multilingual",
                "language_id_map": {"ja": 0, "en": 1},
                "piper_plus": {"language_id": 1},
                "phoneme_id_map": {"_": [0], "^": [1], "$": [2]}
            }"#,
        )
        .unwrap();
        assert!(matches!(
            enabled::Openjtalk::load_with(&ja_capable, false, || {
                Err(DengjenError::FailedToLoadResource("missing dict".into()))
            }),
            Err(DengjenError::FailedToLoadResource(_))
        ));
    }
}
