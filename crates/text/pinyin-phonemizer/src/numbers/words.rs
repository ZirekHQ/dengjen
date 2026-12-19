const DIGITS: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const MAX_CARDINAL_DIGITS: usize = 8;
const MYRIAD: u32 = 10_000;
const THOUSAND: u32 = 1_000;
const PLACES: [(u32, &str); 4] = [(1000, "千"), (100, "百"), (10, "十"), (1, "")];

fn digit(value: u32) -> char {
    DIGITS.get(value as usize).copied().unwrap_or('零')
}

/// Reads a digit string one digit at a time.
pub(super) fn digits(text: &str) -> String {
    text.chars()
        .filter_map(|c| c.to_digit(10))
        .map(digit)
        .collect()
}

/// A value below ten thousand; zero is empty.
fn section(value: u32) -> String {
    let mut spoken = String::new();
    let mut gap = false;
    for (place, unit) in PLACES {
        let at_place = value / place % 10;
        if at_place == 0 {
            gap = !spoken.is_empty();
            continue;
        }
        if std::mem::take(&mut gap) {
            spoken.push('零');
        }
        spoken.push(digit(at_place));
        spoken.push_str(unit);
    }
    spoken
}

// RULE-010
fn cardinal(value: u32) -> String {
    let (high, low) = (value / MYRIAD, value % MYRIAD);
    let spoken = match high {
        0 => section(low),
        _ if low > 0 && low < THOUSAND => format!("{}万零{}", section(high), section(low)),
        _ => format!("{}万{}", section(high), section(low)),
    };
    match spoken.strip_prefix("一十") {
        Some(rest) => format!("十{rest}"),
        None if spoken.is_empty() => digit(0).to_string(),
        None => spoken,
    }
}

/// Reads an integer by value, or digit by digit for leading zeros and very long numbers.
// RULE-238
pub(super) fn integer(text: &str) -> String {
    let leading_zero = text.len() > 1 && text.starts_with('0');
    match text.parse::<u32>() {
        Ok(value) if !leading_zero && text.len() <= MAX_CARDINAL_DIGITS => cardinal(value),
        _ => digits(text),
    }
}
