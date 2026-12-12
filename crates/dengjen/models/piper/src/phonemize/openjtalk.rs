use dengjen_tts_core::{DengjenError, DengjenResult};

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

#[cfg(any(test, feature = "japanese"))]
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

#[cfg(any(test, feature = "japanese"))]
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
    use std::collections::HashMap;

    const BILABIAL: &[&str] = &["m", "my", "b", "by", "p", "py"];
    const ALVEOLAR: &[&str] = &["n", "ny", "t", "ty", "d", "dy", "ts", "ch"];
    const VELAR: &[&str] = &["k", "ky", "kw", "g", "gy", "gw"];
    const SKIP_TOKENS: &[&str] = &["_", "#", "[", "]", "^", "$", "?", "?!", "?.", "?~"];

    /// Maps multi-character Japanese OpenJTalk tokens to Piper-Plus Private Use Area codepoints
    /// (`U+E000..=U+E01C`).
    pub(crate) fn token_to_pua(token: &str) -> Option<char> {
        match token {
            "a:" => Some('\u{E000}'),
            "i:" => Some('\u{E001}'),
            "u:" => Some('\u{E002}'),
            "e:" => Some('\u{E003}'),
            "o:" => Some('\u{E004}'),
            "cl" => Some('\u{E005}'),
            "ky" => Some('\u{E006}'),
            "kw" => Some('\u{E007}'),
            "gy" => Some('\u{E008}'),
            "gw" => Some('\u{E009}'),
            "ty" => Some('\u{E00A}'),
            "dy" => Some('\u{E00B}'),
            "py" => Some('\u{E00C}'),
            "by" => Some('\u{E00D}'),
            "ch" => Some('\u{E00E}'),
            "ts" => Some('\u{E00F}'),
            "sh" => Some('\u{E010}'),
            "zy" => Some('\u{E011}'),
            "hy" => Some('\u{E012}'),
            "ny" => Some('\u{E013}'),
            "my" => Some('\u{E014}'),
            "ry" => Some('\u{E015}'),
            "?!" => Some('\u{E016}'),
            "?." => Some('\u{E017}'),
            "?~" => Some('\u{E018}'),
            "N_m" => Some('\u{E019}'),
            "N_n" => Some('\u{E01A}'),
            "N_ng" => Some('\u{E01B}'),
            "N_uvular" => Some('\u{E01C}'),
            _ => None,
        }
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
            _ => None,
        }
    }

    fn consume_number_span(chars: &[char], start: usize) -> Option<usize> {
        if !chars.get(start).copied().is_some_and(is_ja_digit) {
            return None;
        }
        let mut end = start + 1;
        while let Some(&c) = chars.get(end) {
            let is_inner_sep = matches!(c, ',' | '\u{FF0C}' | '.' | '\u{FF0E}')
                && chars.get(end + 1).copied().is_some_and(is_ja_digit);
            if is_ja_digit(c) || is_ja_magnitude(c) || is_inner_sep {
                end += 1;
            } else {
                break;
            }
        }
        Some(end)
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

    fn try_rewrite_signed_currency(
        out: &mut String,
        chars: &[char],
        cursor: usize,
    ) -> Option<usize> {
        let sign = sign_word(*chars.get(cursor)?)?;
        let unit = chars.get(cursor + 1).copied().and_then(currency_unit)?;
        let end = consume_number_span(chars, cursor + 2)?;
        Some(emit_amount(out, chars, Some(sign), cursor + 2, end, unit))
    }

    fn try_rewrite_prefix_currency(
        out: &mut String,
        chars: &[char],
        cursor: usize,
    ) -> Option<usize> {
        let unit = currency_unit(*chars.get(cursor)?)?;
        if let (Some(sign), Some(end)) = (
            chars.get(cursor + 1).copied().and_then(sign_word),
            consume_number_span(chars, cursor + 2),
        ) {
            return Some(emit_amount(out, chars, Some(sign), cursor + 2, end, unit));
        }
        let end = consume_number_span(chars, cursor + 1)?;
        Some(emit_amount(out, chars, None, cursor + 1, end, unit))
    }

    /// Normalizes signed numeric literals (`-12.5`, `+3.5`) and prefix currency symbols (`¥100`,
    /// `$25`, `€50`, `£20`) into spoken Japanese forms before `jpreprocess` tokenization, while
    /// leaving leading-zero digit sequences (`012`) and decimals (`12.5`) intact for OpenJTalk's
    /// native digit rules.
    pub(crate) fn normalize_numbers_and_currency(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len() + 16);
        let mut cursor = 0usize;
        while let Some(&ch) = chars.get(cursor) {
            let can_open = !follows_value_or_code(&chars, cursor);
            if let Some(next) = can_open
                .then(|| try_rewrite_signed_currency(&mut out, &chars, cursor))
                .flatten()
                .or_else(|| try_rewrite_prefix_currency(&mut out, &chars, cursor))
            {
                cursor = next;
            } else if let Some(sign) = sign_word(ch)
                .filter(|_| can_open && consume_number_span(&chars, cursor + 1).is_some())
            {
                out.push_str(sign);
                cursor += 1;
            } else {
                out.push(ch);
                cursor += 1;
            }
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
                    if matches!(next_ch, '。' | '！' | '？' | '!' | '?' | '.' | '~' | '～') {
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
            '\u{FF5E}' => '~',
            other => other,
        }
    }

    /// Detects the Piper-Plus end-of-sentence marker from the sentence's trailing punctuation.
    pub(crate) fn get_question_type(text: &str) -> &'static str {
        let mut marks: Vec<char> = text.trim().chars().map(ascii_question_punct).collect();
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

    pub(crate) fn labels_to_sentence_for_vocab(
        label_strings: &[String],
        text: &str,
        phoneme_id_map: &HashMap<String, Vec<i64>>,
    ) -> Option<(String, Vec<[i64; 3]>)> {
        let (chars, prosody) = labels_to_tokens_with_prosody(label_strings, text)?;
        let mut sentence = String::with_capacity(chars.len() * 3);
        let mut kept_prosody = Vec::with_capacity(prosody.len());

        for (ch, feat) in chars.into_iter().zip(prosody) {
            if let Some(resolved) = resolve_char_for_vocab(ch, phoneme_id_map) {
                sentence.push(resolved);
                kept_prosody.push(feat);
            }
        }

        (!sentence.is_empty()).then_some((sentence, kept_prosody))
    }
}

#[cfg(feature = "japanese")]
mod enabled {
    use super::format_sentence_output;
    use super::kurihara::{
        labels_to_sentence_for_vocab, normalize_numbers_and_currency, split_sentences,
        strip_control_chars,
    };
    use crate::config::{ModelConfig, PhonemeType};
    use dengjen_tts_core::japanese::{
        catch_phonemization, unset_dictionary_message, JapaneseTokenizer,
    };
    use dengjen_tts_core::{DengjenError, DengjenResult, Phonemes};
    use std::collections::HashMap;
    use std::path::Path;

    pub(super) const SUBJECT: &str = "Japanese OpenJTalk voices";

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

    impl Openjtalk {
        pub(crate) fn load(
            config: &ModelConfig,
            _config_path: &Path,
            records_prosody: bool,
        ) -> DengjenResult<Self> {
            if config.effective_phoneme_type() != PhonemeType::Openjtalk {
                return Ok(Self::default());
            }
            let dict = match JapaneseTokenizer::from_env(SUBJECT)? {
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
                let normalized = normalize_numbers_and_currency(part);
                let maybe_sentence = catch_phonemization(|| {
                    let labels = tokenizer.extract_fullcontext(&normalized)?;
                    Ok(labels_to_sentence_for_vocab(&labels, part, phoneme_id_map))
                })?;
                if let Some((sentence, prosody)) = maybe_sentence {
                    sentences.push(format_sentence_output(
                        sentence,
                        &prosody,
                        self.records_prosody,
                    ));
                }
            }
            Ok(sentences.into())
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
            labels_to_sentence_for_vocab(&labels, "テスト？！", &vocab_v111).unwrap();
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
            labels_to_sentence_for_vocab(&labels, "テスト？！", &vocab_v10).unwrap();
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
}
