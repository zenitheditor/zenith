//! Zero-float money formatting with **two separate tables**:
//! - `ISO_MINOR_UNITS` (official SIX ISO 4217 List One): used to READ
//!   `amount_minor` and as the default exact display precision.
//! - `CLDR_DISPLAY_DIGITS` (CLDR `currencyData.json` `fractions`): optional
//!   short display ONLY when requested, and refused with
//!   [`MoneyError::PrecisionLoss`] if non-zero trailing digits would be lost.

use crate::LocaleData;
use crate::data_generated::{CLDR_DISPLAY_DIGITS, ISO_MINOR_UNITS};
use crate::decimal::group_digits;

/// Maximum safe integer for JSON number inputs (`2^53`).
pub const MAX_SAFE_JSON_INT: i128 = 9_007_199_254_740_991;

/// Display form for currency label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrencyDisplay {
    Auto,
    Code,
}

/// Sign presentation for negative money values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignStyle {
    Standard,
    Accounting,
}

/// Display digit policy. Default is [`Self::IsoExact`] so invoices and
/// payslips never silently drop minor digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CurrencyDigits {
    #[default]
    IsoExact,
    /// CLDR short display digits; refused if non-zero trailing digits would be lost.
    DisplayShort,
}

/// Error returned for invalid money input or currency code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoneyError {
    InvalidAmount,
    UnsafeJsonNumber,
    UnknownCurrency,
    /// Requested short display would drop non-zero minor digits (refused in delivery).
    PrecisionLoss,
}

/// Return official SIX ISO 4217 minor-unit digits for a known 3-letter ASCII uppercase code.
/// Unknown codes (e.g. `"ABC"`) return [`MoneyError::UnknownCurrency`].
pub fn iso_minor_units(code: &str) -> Result<u8, MoneyError> {
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(MoneyError::UnknownCurrency);
    }
    for &(c, digits) in ISO_MINOR_UNITS {
        if c == code {
            return Ok(digits);
        }
    }
    Err(MoneyError::UnknownCurrency)
}

/// Return CLDR short display digits for a known ISO 4217 currency code
/// (NEVER used to read `amount_minor`). Unknown codes return [`MoneyError::UnknownCurrency`].
pub fn cldr_display_digits(code: &str) -> Result<u8, MoneyError> {
    iso_minor_units(code)?;
    for &(c, digits) in CLDR_DISPLAY_DIGITS {
        if c == code {
            return Ok(digits);
        }
    }
    Ok(2)
}

/// Validate a signed base-10 minor-unit digit string (`"-12345"` or `"0"`).
pub fn parse_minor_units_str(raw: &str) -> Result<(bool, String), MoneyError> {
    if raw.is_empty() {
        return Err(MoneyError::InvalidAmount);
    }
    let (neg, body) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
        return Err(MoneyError::InvalidAmount);
    }
    let trimmed = body.trim_start_matches('0');
    if trimmed.is_empty() {
        Ok((false, "0".to_owned()))
    } else {
        Ok((neg, trimmed.to_owned()))
    }
}

/// Validate a JSON integer minor-unit value against `±2^53`.
pub fn parse_minor_units_json_int(value: i128) -> Result<(bool, String), MoneyError> {
    if value.abs() > MAX_SAFE_JSON_INT {
        return Err(MoneyError::UnsafeJsonNumber);
    }
    if value == 0 {
        Ok((false, "0".to_owned()))
    } else if value < 0 {
        Ok((true, value.unsigned_abs().to_string()))
    } else {
        Ok((false, value.to_string()))
    }
}

fn currency_label(currency: &str, locale: &LocaleData, display: CurrencyDisplay) -> String {
    if display == CurrencyDisplay::Code {
        return currency.to_owned();
    }
    locale
        .currency_symbols
        .iter()
        .find(|&&(c, _)| c == currency)
        .map(|&(_, s)| s)
        .unwrap_or(currency)
        .to_owned()
}

/// Formatted monetary amount plus the exact UTF-8 byte offset where the
/// integer part ends (before any fractional separator, or right after the last
/// integer digit for 0-decimal currencies like `JPY`).
/// Used by `align="decimal"` so thousands separators are never mistaken for
/// decimal points (e.g. `JPY 1,234` vs `KWD 1.234`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormattedAmount {
    pub text: String,
    pub integer_end: usize,
}

/// Format minor units using exact ISO 4217 minor units for reading and display.
pub fn format_money(
    negative: bool,
    abs_minor_digits: &str,
    currency: &str,
    locale: &LocaleData,
    display: CurrencyDisplay,
    sign: SignStyle,
) -> Result<String, MoneyError> {
    format_money_parts(negative, abs_minor_digits, currency, locale, display, sign).map(|f| f.text)
}

/// Format minor units with exact ISO 4217 minor units, returning both the
/// formatted text and the exact `integer_end` byte offset.
pub fn format_money_parts(
    negative: bool,
    abs_minor_digits: &str,
    currency: &str,
    locale: &LocaleData,
    display: CurrencyDisplay,
    sign: SignStyle,
) -> Result<FormattedAmount, MoneyError> {
    format_money_with_digits_parts(
        negative,
        abs_minor_digits,
        currency,
        locale,
        display,
        sign,
        CurrencyDigits::IsoExact,
    )
}

/// Format minor units with explicit [`CurrencyDigits`] policy.
/// Always READS `amount_minor` with [`iso_minor_units`].
pub fn format_money_with_digits(
    negative: bool,
    abs_minor_digits: &str,
    currency: &str,
    locale: &LocaleData,
    display: CurrencyDisplay,
    sign: SignStyle,
    digits_policy: CurrencyDigits,
) -> Result<String, MoneyError> {
    format_money_with_digits_parts(
        negative,
        abs_minor_digits,
        currency,
        locale,
        display,
        sign,
        digits_policy,
    )
    .map(|f| f.text)
}

/// Format minor units with explicit [`CurrencyDigits`] policy, returning both
/// the formatted text and the exact `integer_end` byte offset.
pub fn format_money_with_digits_parts(
    negative: bool,
    abs_minor_digits: &str,
    currency: &str,
    locale: &LocaleData,
    display: CurrencyDisplay,
    sign: SignStyle,
    digits_policy: CurrencyDigits,
) -> Result<FormattedAmount, MoneyError> {
    let iso_minor = iso_minor_units(currency)? as usize;
    let is_zero = abs_minor_digits == "0";
    let (int_digits, mut frac_digits) = if iso_minor == 0 {
        (abs_minor_digits.to_owned(), String::new())
    } else if abs_minor_digits.len() <= iso_minor {
        let pad = iso_minor - abs_minor_digits.len();
        let mut frac = String::with_capacity(iso_minor);
        for _ in 0..pad {
            frac.push('0');
        }
        frac.push_str(abs_minor_digits);
        ("0".to_owned(), frac)
    } else {
        let split = abs_minor_digits.len() - iso_minor;
        (
            abs_minor_digits[..split].to_owned(),
            abs_minor_digits[split..].to_owned(),
        )
    };

    if digits_policy == CurrencyDigits::DisplayShort {
        let target = cldr_display_digits(currency)? as usize;
        if target < frac_digits.len() {
            let dropped = &frac_digits[target..];
            if dropped.bytes().any(|b| b != b'0') {
                return Err(MoneyError::PrecisionLoss);
            }
            frac_digits.truncate(target);
        }
    }

    let grouped = group_digits(
        &int_digits,
        locale.group_sep,
        locale.primary_group,
        locale.secondary_group,
    );
    let label = currency_label(currency, locale, display);
    let int_len = grouped.len();
    let mut num = grouped;
    if !frac_digits.is_empty() {
        num.push_str(locale.decimal_sep);
        num.push_str(&frac_digits);
    }
    let is_neg = negative && !is_zero;
    let pat = match (sign, is_neg) {
        (SignStyle::Standard, false) => locale.currency_std_pos,
        (SignStyle::Standard, true) => locale.currency_std_neg,
        (SignStyle::Accounting, false) => locale.currency_acct_pos,
        (SignStyle::Accounting, true) => locale.currency_acct_neg,
    };
    let text = render_currency_pattern(pat, &label, &num, locale.minus_sign);
    let num_start = text.find(&num).unwrap_or(0);
    Ok(FormattedAmount {
        text,
        integer_end: num_start + int_len,
    })
}

/// Convert ASCII digits and decimal/group punctuation to Eastern Arabic-Indic
/// (`٠..=٩`, `٫` U+066B, `٬` U+066C).
pub fn to_arabic_indic(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for ch in s.chars() {
        match ch {
            '0'..='9' => {
                if let Some(d) = char::from_u32(0x0660 + (ch as u32 - '0' as u32)) {
                    out.push(d);
                }
            }
            '.' => out.push('\u{066b}'),
            ',' => out.push('\u{066c}'),
            _ => out.push(ch),
        }
    }
    out
}

/// Format minor units honoring [`crate::NumberingSystem`] (`Auto` follows CLDR
/// `defaultNumberingSystem`, `Latn` forces Western digits, `Native` forces
/// Eastern Arabic-Indic digits for RTL locales).
pub fn format_money_with_numbers(
    negative: bool,
    abs_minor_digits: &str,
    currency: &str,
    locale: &LocaleData,
    display: CurrencyDisplay,
    sign: SignStyle,
    numbers: crate::NumberingSystem,
) -> Result<FormattedAmount, MoneyError> {
    let mut res = format_money_parts(negative, abs_minor_digits, currency, locale, display, sign)?;
    let use_native = match numbers {
        crate::NumberingSystem::Auto => locale.default_native_digits,
        crate::NumberingSystem::Latn => false,
        crate::NumberingSystem::Native => locale.rtl,
    };
    if use_native {
        let prefix = to_arabic_indic(&res.text[..res.integer_end]);
        let suffix = to_arabic_indic(&res.text[res.integer_end..]);
        let new_int_end = prefix.len();
        res.text = format!("{prefix}{suffix}");
        res.integer_end = new_int_end;
    }
    Ok(res)
}

/// Apply CLDR `currencySpacing` (`[[:^S:]&[:^Z:]]` adjacent to `[:digit:]`
/// inserts U+00A0). Handles `{s}{n}` and `{n}{s}` adjacency cleanly.
fn needs_currency_spacing(ch: char) -> bool {
    !matches!(
        ch,
        '$' | '¥'
            | '£'
            | '€'
            | '₹'
            | '₩'
            | '฿'
            | '₫'
            | '₱'
            | '₪'
            | '₴'
            | '₦'
            | '¢'
            | '¤'
    ) && !ch.is_whitespace()
        && ch.is_alphanumeric()
}

fn render_currency_pattern(pat: &str, label: &str, num: &str, minus: &str) -> String {
    let mut out = pat
        .replace("{s}{n}", &{
            if label.chars().last().is_some_and(needs_currency_spacing) {
                format!("{label}\u{00a0}{num}")
            } else {
                format!("{label}{num}")
            }
        })
        .replace("{n}{s}", &{
            if label.chars().next().is_some_and(needs_currency_spacing) {
                format!("{num}\u{00a0}{label}")
            } else {
                format!("{num}{label}")
            }
        });
    out = out.replace("{s}", label);
    out = out.replace("{n}", num);
    out = out.replace("{m}", minus);
    out
}
