//! Exact base-10 / minor-unit sums for paginated table slices.
//!
//! All arithmetic runs in `i128` (never `f64`) over bound data values, never
//! over formatted display text. Each column sums either monetary amounts
//! (`Money`, homogeneous ISO 4217 currency) or plain fixed-scale decimals
//! (`Decimal`, homogeneous scale such as hours, quantity, or days). Mixing
//! kinds, currencies, or scales in one column is rejected explicitly.

use zenith_core::Diagnostic;
use zenith_intl::money::{
    CurrencyDisplay, FormattedAmount, MoneyError, SignStyle, format_money_with_numbers,
};
use zenith_intl::{LocaleData, NumberingSystem};

/// A single exact bound value for one cell in a summed table column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundValue {
    /// Monetary amount in integer minor units of an ISO 4217 currency.
    Money { minor: i128, currency: String },
    /// Plain fixed-scale decimal (e.g. hours, quantity, days).
    /// Actual value is `scaled * 10^(-scale)`.
    Decimal { scaled: i128, scale: u8 },
}

/// Summary sums for one page slice of a paginated table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceSums {
    /// Sum of body rows on pages strictly before this page (`0` on page 0).
    pub carried: BoundValue,
    /// Sum of body rows on this page.
    pub page: BoundValue,
    /// Cumulative sum up to and including this page (`carried + page`).
    pub running: BoundValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ColumnKind {
    Money(String),
    Decimal(u8),
}

impl ColumnKind {
    fn from_value(v: &BoundValue) -> Self {
        match v {
            BoundValue::Money { currency, .. } => Self::Money(currency.clone()),
            BoundValue::Decimal { scale, .. } => Self::Decimal(*scale),
        }
    }

    fn zero(&self) -> BoundValue {
        match self {
            Self::Money(currency) => BoundValue::Money {
                minor: 0,
                currency: currency.clone(),
            },
            Self::Decimal(scale) => BoundValue::Decimal {
                scaled: 0,
                scale: *scale,
            },
        }
    }

    fn make(&self, value: i128) -> BoundValue {
        match self {
            Self::Money(currency) => BoundValue::Money {
                minor: value,
                currency: currency.clone(),
            },
            Self::Decimal(scale) => BoundValue::Decimal {
                scaled: value,
                scale: *scale,
            },
        }
    }
}

fn check_kind(
    table_id: &str,
    column: &str,
    expected: &ColumnKind,
    v: &BoundValue,
) -> Result<i128, Diagnostic> {
    match (expected, v) {
        (ColumnKind::Money(cur), BoundValue::Money { minor, currency }) => {
            if cur != currency {
                return Err(Diagnostic::error(
                    "table.sum_mixed_currency",
                    format!(
                        "table '{table_id}' column '{column}' mixes currencies '{cur}' and '{currency}'"
                    ),
                    None,
                    Some(table_id.to_owned()),
                ));
            }
            Ok(*minor)
        }
        (ColumnKind::Decimal(exp_scale), BoundValue::Decimal { scaled, scale }) => {
            if exp_scale != scale {
                return Err(Diagnostic::error(
                    "table.sum_mixed_scale",
                    format!(
                        "table '{table_id}' column '{column}' mixes decimal scales {exp_scale} and {scale}"
                    ),
                    None,
                    Some(table_id.to_owned()),
                ));
            }
            Ok(*scaled)
        }
        (ColumnKind::Money(_), BoundValue::Decimal { .. })
        | (ColumnKind::Decimal(_), BoundValue::Money { .. }) => Err(Diagnostic::error(
            "table.sum_mixed_kind",
            format!("table '{table_id}' column '{column}' mixes monetary and plain decimal values"),
            None,
            Some(table_id.to_owned()),
        )),
    }
}

/// Compute `(carried, page, running)` sums across page slices using exact
/// `i128` arithmetic.
///
/// Fails with:
/// - `table.sum_mixed_kind` when money and plain decimal values mix.
/// - `table.sum_mixed_currency` when two rows carry different currencies.
/// - `table.sum_mixed_scale` when two decimal rows carry different scales.
/// - `table.sum_invalid_value` when a row lacks a valid bound value.
/// - `table.sum_overflow` when checked `i128` addition overflows.
pub fn compute_slice_sums(
    table_id: &str,
    column: &str,
    slices: &[Vec<Option<BoundValue>>],
    fallback_currency: Option<&str>,
) -> Result<Vec<SliceSums>, Diagnostic> {
    let mut kind: Option<ColumnKind> = None;
    let mut carried: i128 = 0;
    let mut out = Vec::with_capacity(slices.len());

    for (page_idx, slice) in slices.iter().enumerate() {
        let mut page_sum: i128 = 0;
        for (row_idx, cell) in slice.iter().enumerate() {
            let Some(val) = cell else {
                return Err(Diagnostic::error(
                    "table.sum_invalid_value",
                    format!(
                        "table '{table_id}' column '{column}' row {} on page {} has missing or non-numeric bound data",
                        row_idx + 1,
                        page_idx + 1
                    ),
                    None,
                    Some(table_id.to_owned()),
                ));
            };
            let active = match &kind {
                Some(k) => k,
                None => kind.insert(ColumnKind::from_value(val)),
            };
            let n = check_kind(table_id, column, active, val)?;
            page_sum = page_sum.checked_add(n).ok_or_else(|| {
                Diagnostic::error(
                    "table.sum_overflow",
                    format!("table '{table_id}' column '{column}' overflowed i128"),
                    None,
                    Some(table_id.to_owned()),
                )
            })?;
        }
        let running = carried.checked_add(page_sum).ok_or_else(|| {
            Diagnostic::error(
                "table.sum_overflow",
                format!("table '{table_id}' column '{column}' overflowed i128"),
                None,
                Some(table_id.to_owned()),
            )
        })?;
        let active = kind.clone().unwrap_or_else(|| match fallback_currency {
            Some(c) => ColumnKind::Money(c.to_owned()),
            None => ColumnKind::Decimal(0),
        });
        out.push(SliceSums {
            carried: if carried == 0 {
                active.zero()
            } else {
                active.make(carried)
            },
            page: active.make(page_sum),
            running: active.make(running),
        });
        carried = running;
    }

    Ok(out)
}

/// Verify that the final page's `running-sum` equals the caller-supplied total.
pub fn verify_total(
    table_id: &str,
    column: &str,
    sums: &[SliceSums],
    expected: &BoundValue,
) -> Result<(), Diagnostic> {
    let expected_kind = ColumnKind::from_value(expected);
    let Some(last) = sums.last() else {
        let exp_num = check_kind(table_id, column, &expected_kind, expected)?;
        if exp_num == 0 {
            return Ok(());
        }
        return Err(Diagnostic::error(
            "table.verify_total_mismatch",
            format!(
                "table '{table_id}' column '{column}': empty table running-sum 0 does not equal expected total {exp_num}"
            ),
            None,
            Some(table_id.to_owned()),
        ));
    };
    let got_num = check_kind(table_id, column, &expected_kind, &last.running)?;
    let exp_num = check_kind(table_id, column, &expected_kind, expected)?;
    if got_num != exp_num {
        return Err(Diagnostic::error(
            "table.verify_total_mismatch",
            format!(
                "table '{table_id}' column '{column}': running-sum {got_num} does not equal expected total {exp_num}"
            ),
            None,
            Some(table_id.to_owned()),
        ));
    }
    Ok(())
}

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
                CurrencyDisplay::Code,
                SignStyle::Standard,
                numbers,
            )
        }
        BoundValue::Decimal { .. } => Err(MoneyError::InvalidAmount),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(minor: i128, currency: &str) -> Option<BoundValue> {
        Some(BoundValue::Money {
            minor,
            currency: currency.to_owned(),
        })
    }

    fn dec(scaled: i128, scale: u8) -> Option<BoundValue> {
        Some(BoundValue::Decimal { scaled, scale })
    }

    #[test]
    fn exact_page_carried_running_sums_and_verify_total() {
        let slices = vec![
            vec![money(10, "MYR"), money(20, "MYR")],
            vec![money(70, "MYR"), money(1_000, "MYR")],
        ];
        let sums = compute_slice_sums("tbl", "amount", &slices, Some("MYR")).unwrap();
        assert_eq!(
            sums[0].carried,
            BoundValue::Money {
                minor: 0,
                currency: "MYR".to_owned()
            }
        );
        assert_eq!(
            sums[0].page,
            BoundValue::Money {
                minor: 30,
                currency: "MYR".to_owned()
            }
        );
        assert_eq!(
            sums[0].running,
            BoundValue::Money {
                minor: 30,
                currency: "MYR".to_owned()
            }
        );
        assert_eq!(
            sums[1].carried,
            BoundValue::Money {
                minor: 30,
                currency: "MYR".to_owned()
            }
        );
        assert_eq!(
            sums[1].page,
            BoundValue::Money {
                minor: 1_070,
                currency: "MYR".to_owned()
            }
        );
        assert_eq!(
            sums[1].running,
            BoundValue::Money {
                minor: 1_100,
                currency: "MYR".to_owned()
            }
        );

        verify_total(
            "tbl",
            "amount",
            &sums,
            &BoundValue::Money {
                minor: 1_100,
                currency: "MYR".to_owned(),
            },
        )
        .unwrap();

        let err = verify_total(
            "tbl",
            "amount",
            &sums,
            &BoundValue::Money {
                minor: 1_099,
                currency: "MYR".to_owned(),
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "table.verify_total_mismatch");
    }

    #[test]
    fn exact_plain_decimal_sums_for_hours_and_quantities() {
        // 1.50 h + 2.75 h = 4.25 h on page 1, + 0.50 h = 4.75 h cumulative.
        let slices = vec![vec![dec(150, 2), dec(275, 2)], vec![dec(50, 2)]];
        let sums = compute_slice_sums("tbl", "hours", &slices, None).unwrap();
        assert_eq!(
            sums[0].running,
            BoundValue::Decimal {
                scaled: 425,
                scale: 2
            }
        );
        assert_eq!(
            sums[1].carried,
            BoundValue::Decimal {
                scaled: 425,
                scale: 2
            }
        );
        assert_eq!(
            sums[1].page,
            BoundValue::Decimal {
                scaled: 50,
                scale: 2
            }
        );
        assert_eq!(
            sums[1].running,
            BoundValue::Decimal {
                scaled: 475,
                scale: 2
            }
        );
    }

    #[test]
    fn rejects_mixed_kind_currency_scale_and_missing_values() {
        let mixed_kind = vec![vec![money(100, "MYR"), dec(100, 2)]];
        assert_eq!(
            compute_slice_sums("tbl", "col", &mixed_kind, None)
                .unwrap_err()
                .code,
            "table.sum_mixed_kind"
        );

        let mixed_cur = vec![vec![money(100, "MYR"), money(100, "USD")]];
        assert_eq!(
            compute_slice_sums("tbl", "col", &mixed_cur, None)
                .unwrap_err()
                .code,
            "table.sum_mixed_currency"
        );

        let mixed_scale = vec![vec![dec(100, 2), dec(10, 1)]];
        assert_eq!(
            compute_slice_sums("tbl", "col", &mixed_scale, None)
                .unwrap_err()
                .code,
            "table.sum_mixed_scale"
        );

        let missing = vec![vec![money(100, "MYR"), None]];
        assert_eq!(
            compute_slice_sums("tbl", "col", &missing, None)
                .unwrap_err()
                .code,
            "table.sum_invalid_value"
        );
    }

    #[test]
    fn large_exact_integers_beyond_f64_precision() {
        let big = 9_007_199_254_740_993i128; // 2^53 + 1
        let slices = vec![vec![money(big, "EUR"), money(1, "EUR")]];
        let sums = compute_slice_sums("tbl", "amount", &slices, Some("EUR")).unwrap();
        assert_eq!(
            sums[0].running,
            BoundValue::Money {
                minor: 9_007_199_254_740_994i128,
                currency: "EUR".to_owned(),
            }
        );
    }
}
