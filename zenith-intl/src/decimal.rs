//! Pure-Rust, zero-float decimal formatting, rounding (`half away from zero`),
//! regional grouping (`3,3` vs `3,2` for `ta-IN`), and exact unit-fraction
//! percentage shifting (`"0.06"` → `"6%"`).

use crate::LocaleData;

/// Split a signed base-10 decimal string into `(negative, int_digits, frac_digits)`.
/// Rejects whitespace, exponents, NaN/Inf, and non-digit characters.
pub fn parse_decimal(raw: &str) -> Result<(bool, String, String), &'static str> {
    if raw.is_empty() {
        return Err("empty decimal string");
    }
    let (negative, body) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => match raw.strip_prefix('+') {
            Some(rest) => (false, rest),
            None => (false, raw),
        },
    };
    if body.is_empty() {
        return Err("missing digits");
    }
    let (int_raw, frac_raw) = match body.split_once('.') {
        Some((i, f)) => {
            if f.contains('.') {
                return Err("multiple decimal points");
            }
            (i, f)
        }
        None => (body, ""),
    };
    if int_raw.is_empty() && frac_raw.is_empty() {
        return Err("missing digits");
    }
    if !int_raw.bytes().all(|b| b.is_ascii_digit()) || !frac_raw.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("invalid digit in decimal");
    }
    let int_trimmed = int_raw.trim_start_matches('0');
    let int_digits = if int_trimmed.is_empty() {
        "0".to_owned()
    } else {
        int_trimmed.to_owned()
    };
    let is_zero = int_digits == "0" && frac_raw.bytes().all(|b| b == b'0');
    Ok((negative && !is_zero, int_digits, frac_raw.to_owned()))
}

/// Round `(int_digits, frac_digits)` to `precision` fractional digits using
/// **half away from zero** (`2.5` → `3`, `-2.5` → `-3`, `0.005` → `0.01`).
pub fn round_half_away(int_digits: &str, frac_digits: &str, precision: usize) -> (String, String) {
    if frac_digits.len() <= precision {
        let mut frac = frac_digits.to_owned();
        while frac.len() < precision {
            frac.push('0');
        }
        return (int_digits.to_owned(), frac);
    }
    let next_digit = frac_digits.as_bytes()[precision] - b'0';
    let round_up = next_digit >= 5;
    let mut digits: Vec<u8> = Vec::with_capacity(int_digits.len() + precision);
    digits.extend(int_digits.bytes().map(|b| b - b'0'));
    digits.extend(frac_digits.bytes().take(precision).map(|b| b - b'0'));
    if round_up {
        let mut carry = 1u8;
        for d in digits.iter_mut().rev() {
            let sum = *d + carry;
            if sum >= 10 {
                *d = sum - 10;
                carry = 1;
            } else {
                *d = sum;
                carry = 0;
                break;
            }
        }
        if carry == 1 {
            digits.insert(0, 1);
        }
    }
    let split = digits.len() - precision;
    let int_out: String = digits[..split].iter().map(|d| (b'0' + d) as char).collect();
    let frac_out: String = digits[split..].iter().map(|d| (b'0' + d) as char).collect();
    (int_out, frac_out)
}

/// Insert `group_sep` into unsigned ASCII `int_digits` using CLDR
/// `(primary_group, secondary_group)` (e.g. `(3, 3)` → `1,234,567`,
/// `(3, 2)` for `ta-IN` → `12,34,567`).
pub fn group_digits(int_digits: &str, group_sep: &str, primary: u8, secondary: u8) -> String {
    let p = primary as usize;
    let s = secondary as usize;
    let len = int_digits.len();
    if p == 0 || len <= p {
        return int_digits.to_owned();
    }
    let bytes = int_digits.as_bytes();
    let mut parts: Vec<&str> = Vec::new();
    let mut end = len;
    let first_start = end - p;
    parts.push(std::str::from_utf8(&bytes[first_start..end]).unwrap_or(""));
    end = first_start;
    while end > 0 {
        let step = if s > 0 { s } else { p };
        let start = end.saturating_sub(step);
        parts.push(std::str::from_utf8(&bytes[start..end]).unwrap_or(""));
        end = start;
    }
    parts.reverse();
    parts.join(group_sep)
}

/// Format a number string with optional `precision`.
/// When `precision` is `None`, **no rounding occurs**: all given digits stay verbatim.
pub fn format_number(
    raw: &str,
    locale: &LocaleData,
    precision: Option<usize>,
) -> Result<String, &'static str> {
    let (neg, int_d, frac_d) = parse_decimal(raw)?;
    let (int_f, frac_f) = match precision {
        Some(p) => round_half_away(&int_d, &frac_d, p),
        None => (int_d, frac_d),
    };
    let grouped = group_digits(
        &int_f,
        locale.group_sep,
        locale.primary_group,
        locale.secondary_group,
    );
    let mut out = String::new();
    if neg {
        out.push_str(locale.minus_sign);
    }
    out.push_str(&grouped);
    if !frac_f.is_empty() {
        out.push_str(locale.decimal_sep);
        out.push_str(&frac_f);
    }
    Ok(out)
}

/// Format a unit-fraction percent string (`"0.06"` → `"6%"`, `"0.125"` → `"12.5%"`).
/// Exact base-10 decimal shift by 2 places — zero float arithmetic.
/// When `precision` is `None`, no rounding occurs.
pub fn format_percent(
    raw: &str,
    locale: &LocaleData,
    precision: Option<usize>,
) -> Result<String, &'static str> {
    let (neg, mut int_d, frac_d) = parse_decimal(raw)?;
    // Shift decimal point right by 2 places.
    let mut frac_bytes = frac_d.into_bytes();
    let shift = 2usize;
    let new_frac = if frac_bytes.len() >= shift {
        int_d.push(frac_bytes[0] as char);
        int_d.push(frac_bytes[1] as char);
        frac_bytes.drain(0..2);
        String::from_utf8(frac_bytes).unwrap_or_default()
    } else if frac_bytes.len() == 1 {
        int_d.push(frac_bytes[0] as char);
        int_d.push('0');
        String::new()
    } else {
        int_d.push_str("00");
        String::new()
    };
    let int_trimmed = int_d.trim_start_matches('0');
    let int_clean = if int_trimmed.is_empty() {
        "0"
    } else {
        int_trimmed
    };
    let (int_f, frac_f) = match precision {
        Some(p) => round_half_away(int_clean, &new_frac, p),
        None => (int_clean.to_owned(), new_frac),
    };
    let is_zero = int_f == "0" && frac_f.bytes().all(|b| b == b'0');
    let grouped = group_digits(
        &int_f,
        locale.group_sep,
        locale.primary_group,
        locale.secondary_group,
    );
    let mut out = String::new();
    if neg && !is_zero {
        out.push_str(locale.minus_sign);
    }
    out.push_str(locale.percent_prefix);
    out.push_str(&grouped);
    if !frac_f.is_empty() {
        out.push_str(locale.decimal_sep);
        out.push_str(&frac_f);
    }
    out.push_str(locale.percent_suffix);
    Ok(out)
}
