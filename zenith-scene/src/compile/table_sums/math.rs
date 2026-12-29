//! Exact `i128` minor-unit and fixed-scale decimal sum arithmetic.

use zenith_core::Diagnostic;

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
