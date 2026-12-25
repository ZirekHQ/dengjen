//! Characters and words that carry meaning around Japanese numbers.

/// Units that follow a counted number. A longer unit stands before a shorter one it starts with.
pub(super) const COUNTER_UNITS: &[&str] = &[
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

pub(super) fn is_ja_digit(c: char) -> bool {
    c.is_ascii_digit() || ('\u{FF10}'..='\u{FF19}').contains(&c)
}

pub(super) fn is_ja_magnitude(c: char) -> bool {
    matches!(c, '十' | '百' | '千' | '万' | '億' | '兆' | '京')
}

pub(super) fn is_kanji_numeral(c: char) -> bool {
    is_ja_magnitude(c)
        || matches!(
            c,
            '〇' | '零' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九'
        )
}

pub(super) fn is_numeral(c: char) -> bool {
    is_ja_digit(c) || is_kanji_numeral(c)
}

pub(super) fn is_digit_or_latin(c: char) -> bool {
    is_ja_digit(c)
        || c.is_ascii_alphabetic()
        || ('\u{FF21}'..='\u{FF3A}').contains(&c)
        || ('\u{FF41}'..='\u{FF5A}').contains(&c)
}

pub(super) fn is_katakana(c: char) -> bool {
    matches!(c, '\u{30A1}'..='\u{30FA}' | '\u{30FC}' | '\u{FF66}'..='\u{FF9F}')
}

pub(super) fn is_katakana_or_kanji(c: char) -> bool {
    is_katakana(c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)
}

pub(super) fn is_decimal_point(c: char) -> bool {
    matches!(c, '.' | '\u{FF0E}')
}

pub(super) fn is_range_separator(c: char) -> bool {
    matches!(
        c,
        '-' | '~' | '\u{FF0D}' | '\u{2013}' | '\u{301C}' | '\u{FF5E}'
    )
}

pub(super) fn is_unit_symbol(c: char) -> bool {
    matches!(
        c,
        '%' | '％' | '℃' | '℉' | '°' | '²' | '³' | '㎞' | '㎏' | '㎝' | '㎜' | '㎡'
    )
}

/// Labels that a reference number follows, as in `図.1`.
pub(super) fn is_reference_label(c: char) -> bool {
    matches!(
        c,
        '図' | '表' | '問' | '式' | '注' | '項' | '条' | '章' | '節'
    )
}

pub(super) fn sign_word(c: char) -> Option<&'static str> {
    match c {
        '-' | '\u{2212}' | '\u{FF0D}' => Some("マイナス"),
        '+' | '\u{FF0B}' => Some("プラス"),
        _ => None,
    }
}

pub(super) fn currency_unit(c: char) -> Option<&'static str> {
    match c {
        '\u{00A5}' | '\u{FFE5}' => Some("円"),
        '$' | '\u{FF04}' => Some("ドル"),
        '\u{20AC}' => Some("ユーロ"),
        '\u{00A3}' | '\u{FFE1}' => Some("ポンド"),
        '\u{20A9}' | '\u{FFE6}' => Some("ウォン"),
        _ => None,
    }
}
