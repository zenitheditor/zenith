//! Exact `i128` minor-unit and fixed-scale decimal aggregate arithmetic.

use zenith_core::{AggregateOp, Diagnostic};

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

/// Summary aggregate values for one page slice of a paginated table.
///
/// For `Sum` and `Count`, all three fields are always `Some` (using `0` when
/// no rows precede the page or when a slice is empty). For `First`, `Last`,
/// `Min`, and `Max`, `carried` is `None` before the first row and `page` is
/// `None` on empty slices; `running` retains the earlier value across empty
/// slices once a row has been seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceAggregate {
    /// Aggregate over body rows on pages strictly before this page.
    pub carried: Option<BoundValue>,
    /// Aggregate over body rows on this page.
    pub page: Option<BoundValue>,
    /// Aggregate over body rows up to and including this page.
    pub running: Option<BoundValue>,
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

fn missing_value_error(
    table_id: &str,
    column: &str,
    page_idx: usize,
    row_idx: usize,
) -> Diagnostic {
    Diagnostic::error(
        "table.sum_invalid_value",
        format!(
            "table '{table_id}' column '{column}' row {} on page {} has missing or non-numeric bound data",
            row_idx + 1,
            page_idx + 1
        ),
        None,
        Some(table_id.to_owned()),
    )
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
                return Err(missing_value_error(table_id, column, page_idx, row_idx));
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

/// Compute `(carried, page, running)` aggregates across page slices using exact
/// `i128` arithmetic and comparisons.
///
/// Every row is validated against the column kind (even for `First` and `Last`).
/// Work is linear in the total number of rows.
pub fn compute_slice_aggregates(
    op: AggregateOp,
    table_id: &str,
    column: &str,
    slices: &[Vec<Option<BoundValue>>],
    fallback_currency: Option<&str>,
) -> Result<Vec<SliceAggregate>, Diagnostic> {
    match op {
        AggregateOp::Sum | AggregateOp::Count => {
            let sums = compute_slice_sums(table_id, column, slices, fallback_currency)?;
            Ok(sums
                .into_iter()
                .map(|s| SliceAggregate {
                    carried: Some(s.carried),
                    page: Some(s.page),
                    running: Some(s.running),
                })
                .collect())
        }
        AggregateOp::First | AggregateOp::Last | AggregateOp::Min | AggregateOp::Max => {
            let mut kind: Option<ColumnKind> = None;
            let mut carried_val: Option<i128> = None;
            let mut out = Vec::with_capacity(slices.len());

            for (page_idx, slice) in slices.iter().enumerate() {
                let mut page_val: Option<i128> = None;
                for (row_idx, cell) in slice.iter().enumerate() {
                    let Some(val) = cell else {
                        return Err(missing_value_error(table_id, column, page_idx, row_idx));
                    };
                    let active = match &kind {
                        Some(k) => k,
                        None => kind.insert(ColumnKind::from_value(val)),
                    };
                    let n = check_kind(table_id, column, active, val)?;
                    page_val = Some(match (op, page_val) {
                        (AggregateOp::First, Some(cur)) => cur,
                        (AggregateOp::First, None) => n,
                        (AggregateOp::Last, _) => n,
                        (AggregateOp::Min, Some(cur)) => cur.min(n),
                        (AggregateOp::Min, None) => n,
                        (AggregateOp::Max, Some(cur)) => cur.max(n),
                        (AggregateOp::Max, None) => n,
                        (AggregateOp::Sum | AggregateOp::Count, _) => n,
                    });
                }
                let running_val = match op {
                    AggregateOp::First => carried_val.or(page_val),
                    AggregateOp::Last => page_val.or(carried_val),
                    AggregateOp::Min => match (carried_val, page_val) {
                        (Some(c), Some(p)) => Some(c.min(p)),
                        (c, p) => c.or(p),
                    },
                    AggregateOp::Max => match (carried_val, page_val) {
                        (Some(c), Some(p)) => Some(c.max(p)),
                        (c, p) => c.or(p),
                    },
                    AggregateOp::Sum | AggregateOp::Count => carried_val.or(page_val),
                };
                out.push(SliceAggregate {
                    carried: carried_val.and_then(|v| kind.as_ref().map(|k| k.make(v))),
                    page: page_val.and_then(|v| kind.as_ref().map(|k| k.make(v))),
                    running: running_val.and_then(|v| kind.as_ref().map(|k| k.make(v))),
                });
                carried_val = running_val;
            }

            Ok(out)
        }
    }
}

fn verify_running_value(
    table_id: &str,
    column: &str,
    running: Option<&BoundValue>,
    expected: &BoundValue,
    is_total: bool,
) -> Result<(), Diagnostic> {
    let expected_kind = ColumnKind::from_value(expected);
    let Some(last_running) = running else {
        if is_total {
            let exp_num = check_kind(table_id, column, &expected_kind, expected)?;
            if exp_num == 0 {
                return Ok(());
            }
        }
        let label = if is_total { "total" } else { "aggregate" };
        return Err(Diagnostic::error(
            "table.verify_total_mismatch",
            format!(
                "table '{table_id}' aggregate '{column}': empty table {label} does not equal expected value"
            ),
            None,
            Some(table_id.to_owned()),
        ));
    };
    let got_num = check_kind(table_id, column, &expected_kind, last_running)?;
    let exp_num = check_kind(table_id, column, &expected_kind, expected)?;
    if got_num != exp_num {
        let label = if is_total { "total" } else { "aggregate value" };
        return Err(Diagnostic::error(
            "table.verify_total_mismatch",
            format!(
                "table '{table_id}' aggregate '{column}': computed {label} does not equal expected value"
            ),
            None,
            Some(table_id.to_owned()),
        ));
    }
    Ok(())
}

/// Verify that the final page's `running-sum` equals the caller-supplied total.
pub fn verify_total(
    table_id: &str,
    column: &str,
    sums: &[SliceSums],
    expected: &BoundValue,
) -> Result<(), Diagnostic> {
    verify_running_value(
        table_id,
        column,
        sums.last().map(|s| &s.running),
        expected,
        true,
    )
}

/// Verify that the final page's `running` aggregate value equals the
/// caller-supplied expected value.
pub fn verify_aggregate_total(
    op: AggregateOp,
    table_id: &str,
    column: &str,
    aggregates: &[SliceAggregate],
    expected: &BoundValue,
) -> Result<(), Diagnostic> {
    let is_total = match op {
        AggregateOp::Sum | AggregateOp::Count => true,
        AggregateOp::First | AggregateOp::Last | AggregateOp::Min | AggregateOp::Max => false,
    };
    verify_running_value(
        table_id,
        column,
        aggregates.last().and_then(|s| s.running.as_ref()),
        expected,
        is_total,
    )
}
