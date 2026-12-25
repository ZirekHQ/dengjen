//! Voice vocabularies shared by the unit tests of the Japanese modules.

use std::collections::HashMap;

const V1_11: &[&str] = &[
    "_", "^", "$", "?", "\u{E016}", "\u{E017}", "\u{E018}", "#", "[", "]", "a", "i", "u", "e", "o",
    "A", "I", "U", "E", "O", "\u{E000}", "\u{E001}", "\u{E002}", "\u{E003}", "\u{E004}", "N",
    "\u{E019}", "\u{E01A}", "\u{E01B}", "\u{E01C}", "\u{E005}", "q", "k", "\u{E006}", "\u{E007}",
    "g", "\u{E008}", "\u{E009}", "t", "\u{E00A}", "d", "\u{E00B}", "p", "\u{E00C}", "b",
    "\u{E00D}", "\u{E00E}", "\u{E00F}", "s", "\u{E010}", "z", "j", "\u{E011}", "f", "h",
    "\u{E012}", "v", "n", "\u{E013}", "m", "\u{E014}", "r", "\u{E015}", "w", "y",
];

/// The older vocabulary, without `U+E016..=U+E01C` and without uppercase `A/I/U/E/O`.
const CSS10_JA_V1_0: &[&str] = &[
    "_", "^", "$", "?", "#", "[", "]", "a", "i", "u", "e", "o", "\u{E000}", "\u{E001}", "\u{E002}",
    "\u{E003}", "\u{E004}", "N", "\u{E005}", "q", "k", "\u{E006}", "\u{E007}", "g", "\u{E008}",
    "\u{E009}", "t", "\u{E00A}", "d", "\u{E00B}", "p", "\u{E00C}", "b", "\u{E00D}", "\u{E00E}",
    "\u{E00F}", "s", "\u{E010}", "z", "j", "\u{E011}", "f", "h", "\u{E012}", "v", "n", "\u{E013}",
    "m", "\u{E014}", "r", "\u{E015}", "w", "y",
];

pub(super) fn v1_11_vocab() -> HashMap<String, Vec<i64>> {
    numbered(V1_11)
}

pub(super) fn css10_ja_v1_0_vocab() -> HashMap<String, Vec<i64>> {
    numbered(CSS10_JA_V1_0)
}

fn numbered(symbols: &[&str]) -> HashMap<String, Vec<i64>> {
    (0..)
        .zip(symbols)
        .map(|(id, symbol)| (symbol.to_string(), vec![id]))
        .collect()
}
