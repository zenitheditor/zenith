//! Parsing and locale-aware formatting for exact table sum values.

use zenith_core::{DataContext, Diagnostic};
use zenith_intl::money::{
    CurrencyDisplay, FormattedAmount, MoneyError, SignStyle, format_money_with_numbers,
};
use zenith_intl::{LocaleData, NumberingSystem};

use super::math::BoundValue;

/// Format an exact monetary [`BoundValue`] using the document locale and numbering system.
pub fn format_bound_money(
    value: &BoundValue,
    locale: &LocaleData,
    numbers: NumberingSystem,
) -> Result<FormattedAmount, MoneyError> {
    match value {
        BoundValue::Money { minor, currency } => {
            let negative = *minor < 0;
            let abs_digits = minor.unsigned_abs().to_string();
            format_money_with_numbers(
                negative,
                &abs_digits,
                currency,
                locale,
                CurrencyDisplay::Auto,
                SignStyle::Standard,
                numbers,
            )
        }
        BoundValue::Decimal { .. } => Err(MoneyError::InvalidAmount),
    }
}

/// Parse a flattened `DataContext` plain base-10 decimal string
/// (`"12.34"`, `"-5"`, `"150"`). Never parses JSON, never parses formatted
/// display text, and never touches `f64`.
pub(super) fn parse_bound_value(raw: &str) -> Option<BoundValue> {
    let s = raw.trim();
    let (neg, rest) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, f),
        None => (rest, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.bytes().all(|b| b.is_ascii_digit())
        || !frac_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut digits = String::with_capacity(int_part.len() + frac_part.len());
    digits.push_str(int_part);
    digits.push_str(frac_part);
    let abs = digits.parse::<i128>().ok()?;
    let scaled = if neg { abs.checked_neg()? } else { abs };
    let scale = u8::try_from(frac_part.len()).ok()?;
    Some(BoundValue::Decimal { scaled, scale })
}

fn group_digits(int_digits: &str, group_sep: &str, primary: u8, secondary: u8) -> String {
    let p = primary as usize;
    let s = if secondary == 0 {
        p
    } else {
        secondary as usize
    };
    if p == 0 || int_digits.len() <= p {
        return int_digits.to_owned();
    }
    let mut rev_chunks: Vec<&str> = Vec::new();
    let mut end = int_digits.len();
    rev_chunks.push(&int_digits[end - p..end]);
    end -= p;
    while end > 0 {
        let start = end.saturating_sub(s);
        rev_chunks.push(&int_digits[start..end]);
        end = start;
    }
    rev_chunks.reverse();
    rev_chunks.join(group_sep)
}

pub(super) fn format_bound_value(
    table_id: &str,
    column: &str,
    value: &BoundValue,
    locale: Option<&LocaleData>,
    numbers: NumberingSystem,
) -> Result<String, Diagnostic> {
    let Some(loc) = locale.or_else(|| zenith_intl::resolve_locale("en-US")) else {
        return Err(Diagnostic::error(
            "table.sum_invalid_value",
            format!("table '{table_id}' column '{column}': no locale available to format sum"),
            None,
            Some(table_id.to_owned()),
        ));
    };
    let use_native = match numbers {
        NumberingSystem::Auto => loc.default_native_digits,
        NumberingSystem::Latn => false,
        NumberingSystem::Native => loc.rtl,
    };
    match value {
        BoundValue::Money { .. } => format_bound_money(value, loc, numbers)
            .map(|fmt| fmt.text)
            .map_err(|err| {
                Diagnostic::error(
                    "table.sum_invalid_value",
                    format!(
                        "table '{table_id}' column '{column}': failed to format monetary sum ({err:?})"
                    ),
                    None,
                    Some(table_id.to_owned()),
                )
            }),
        BoundValue::Decimal { scaled, scale } => {
            let neg = *scaled < 0;
            let abs = scaled.unsigned_abs().to_string();
            let s = *scale as usize;
            let (int_raw, frac_raw) = if s == 0 {
                (abs.as_str(), String::new())
            } else if abs.len() <= s {
                let mut frac = String::with_capacity(s);
                for _ in 0..(s - abs.len()) {
                    frac.push('0');
                }
                frac.push_str(&abs);
                ("0", frac)
            } else {
                let split = abs.len() - s;
                (&abs[..split], abs[split..].to_owned())
            };
            let grouped = group_digits(
                int_raw,
                loc.group_sep,
                loc.primary_group,
                loc.secondary_group,
            );
            let mut out = String::new();
            if neg {
                out.push_str(loc.minus_sign);
            }
            out.push_str(&grouped);
            if !frac_raw.is_empty() {
                out.push_str(loc.decimal_sep);
                out.push_str(&frac_raw);
            }
            if use_native {
                Ok(zenith_intl::money::to_arabic_indic(&out))
            } else {
                Ok(out)
            }
        }
    }
}

pub(super) fn lookup_bound_value(data: &DataContext, path: &str) -> Option<BoundValue> {
    if let (Some(minor_str), Some(cur)) = (
        data.get(&format!("{path}.amount_minor")),
        data.get(&format!("{path}.currency")),
    ) {
        let minor = minor_str.parse::<i128>().ok()?;
        if cur.len() == 3 && cur.bytes().all(|b| b.is_ascii_uppercase()) {
            return Some(BoundValue::Money {
                minor,
                currency: cur.to_owned(),
            });
        }
    }
    data.get(path).and_then(parse_bound_value)
}
