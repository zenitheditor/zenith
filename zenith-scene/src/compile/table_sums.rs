//! Exact base-10 / minor-unit sums for paginated table slices.
//!
//! All arithmetic runs in `i128` (never `f64`) over bound data values, never
//! over formatted display text. Each column sums either monetary amounts
//! (`Money`, homogeneous ISO 4217 currency) or plain fixed-scale decimals
//! (`Decimal`, homogeneous scale such as hours, quantity, or days). Mixing
//! kinds, currencies, or scales in one column is rejected explicitly.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{DataContext, Diagnostic, Document, Node, TableNode, TableRow};
use zenith_intl::money::{
    CurrencyDisplay, FormattedAmount, MoneyError, SignStyle, format_money_with_numbers,
};
use zenith_intl::{LocaleData, NumberingSystem};

use super::field::TableSumMap;
use super::table_flow::TableFlowAssignments;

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

/// Parse a flattened `DataContext` plain base-10 decimal string
/// (`"12.34"`, `"-5"`, `"150"`). Never parses JSON, never parses formatted
/// display text, and never touches `f64`.
fn parse_bound_value(raw: &str) -> Option<BoundValue> {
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

fn format_bound_value(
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

fn lookup_bound_value(data: &DataContext, path: &str) -> Option<BoundValue> {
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

fn extract_row_data_ref<'a>(
    table_id: &str,
    column: &str,
    row_num: usize,
    row: &'a TableRow,
    col_idx: usize,
) -> Result<&'a str, Diagnostic> {
    let Some(cell) = row.cells.get(col_idx) else {
        return Err(Diagnostic::error(
            "table.sum_invalid_value",
            format!(
                "table '{table_id}' column '{column}' row {row_num} has no cell at index {col_idx}"
            ),
            None,
            Some(table_id.to_owned()),
        ));
    };
    let mut found: Option<&'a str> = None;
    for child in &cell.children {
        if let Node::Text(t) = child {
            for span in &t.spans {
                if let Some(r) = span.data_ref.as_deref() {
                    if found.is_some() {
                        return Err(Diagnostic::error(
                            "table.sum_invalid_value",
                            format!(
                                "table '{table_id}' column '{column}' row {row_num} has multiple data-ref bindings"
                            ),
                            None,
                            Some(table_id.to_owned()),
                        ));
                    }
                    found = Some(r);
                }
            }
        }
    }
    found.ok_or_else(|| {
        Diagnostic::error(
            "table.sum_invalid_value",
            format!("table '{table_id}' column '{column}' row {row_num} has no data-ref binding"),
            None,
            Some(table_id.to_owned()),
        )
    })
}

fn component_has_sum_or_verify(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Field(f) => matches!(
            f.field_type.as_str(),
            "page-sum" | "running-sum" | "carried-sum"
        ),
        Node::Table(t) => {
            t.verify_total.is_some()
                || t.rows.iter().any(|r| {
                    r.cells
                        .iter()
                        .any(|c| component_has_sum_or_verify(&c.children))
                })
        }
        Node::Frame(f) => component_has_sum_or_verify(&f.children),
        Node::Group(g) => component_has_sum_or_verify(&g.children),
        Node::Unknown(u) => component_has_sum_or_verify(&u.children),
        Node::Rect(_)
        | Node::Ellipse(_)
        | Node::Line(_)
        | Node::Text(_)
        | Node::Code(_)
        | Node::Image(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Toc(_)
        | Node::Footnote(_)
        | Node::Shape(_)
        | Node::Connector(_)
        | Node::Pattern(_)
        | Node::Chart(_)
        | Node::Light(_)
        | Node::Mesh(_) => false,
    })
}

fn collect_sum_requests(
    doc: &Document,
    nodes: &[Node],
    reqs: &mut BTreeSet<(String, String)>,
    verify_targets: &mut Vec<(String, String)>,
    seen_flows: &mut BTreeMap<String, (String, String)>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for node in nodes {
        match node {
            Node::Field(f) => {
                if matches!(
                    f.field_type.as_str(),
                    "page-sum" | "running-sum" | "carried-sum"
                ) {
                    match (f.target.as_deref(), f.column.as_deref()) {
                        (Some(t), Some(c)) => {
                            reqs.insert((t.to_owned(), c.to_owned()));
                        }
                        _ => {
                            diagnostics.push(Diagnostic::error(
                                "table.sum_invalid_value",
                                format!(
                                    "field '{}': '{}' requires both target=\"<table-id>\" and column=\"<index>\"",
                                    f.id, f.field_type
                                ),
                                f.source_span,
                                Some(f.id.clone()),
                            ));
                        }
                    }
                }
            }
            Node::Table(t) => {
                if let Some(vt) = t.verify_total.as_deref() {
                    match t.flows.as_deref() {
                        None => verify_targets.push((t.id.clone(), vt.to_owned())),
                        Some(fid) => match seen_flows.get(fid) {
                            None => {
                                seen_flows.insert(fid.to_owned(), (t.id.clone(), vt.to_owned()));
                                verify_targets.push((t.id.clone(), vt.to_owned()));
                            }
                            Some((_, prev_vt)) if prev_vt == vt => {}
                            Some((prev_id, prev_vt)) => {
                                diagnostics.push(Diagnostic::error(
                                    "table.verify_total_mismatch",
                                    format!(
                                        "flow '{fid}': conflicting verify-total between table '{prev_id}' ({prev_vt:?}) and table '{}' ({vt:?})",
                                        t.id
                                    ),
                                    t.source_span,
                                    Some(t.id.clone()),
                                ));
                            }
                        },
                    }
                }
                for row in &t.rows {
                    for cell in &row.cells {
                        collect_sum_requests(
                            doc,
                            &cell.children,
                            reqs,
                            verify_targets,
                            seen_flows,
                            diagnostics,
                        );
                    }
                }
            }
            Node::Frame(f) => collect_sum_requests(
                doc,
                &f.children,
                reqs,
                verify_targets,
                seen_flows,
                diagnostics,
            ),
            Node::Group(g) => collect_sum_requests(
                doc,
                &g.children,
                reqs,
                verify_targets,
                seen_flows,
                diagnostics,
            ),
            Node::Unknown(u) => collect_sum_requests(
                doc,
                &u.children,
                reqs,
                verify_targets,
                seen_flows,
                diagnostics,
            ),
            Node::Instance(inst) => {
                if let Some(comp_id) = inst.component.as_deref()
                    && let Some(comp) = doc.components.iter().find(|c| c.id == comp_id)
                    && component_has_sum_or_verify(&comp.children)
                {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "instance '{}' references component '{comp_id}' containing a table sum field or verify-total, which is not supported inside component instances",
                            inst.id
                        ),
                        inst.source_span,
                        Some(inst.id.clone()),
                    ));
                }
            }
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
}

fn find_table_on_page<'a>(nodes: &'a [Node], target_id: &str) -> Option<&'a TableNode> {
    for node in nodes {
        match node {
            Node::Table(t) if t.id == target_id => return Some(t),
            Node::Table(t) => {
                for row in &t.rows {
                    for cell in &row.cells {
                        if let Some(found) = find_table_on_page(&cell.children, target_id) {
                            return Some(found);
                        }
                    }
                }
            }
            Node::Frame(f) => {
                if let Some(found) = find_table_on_page(&f.children, target_id) {
                    return Some(found);
                }
            }
            Node::Group(g) => {
                if let Some(found) = find_table_on_page(&g.children, target_id) {
                    return Some(found);
                }
            }
            Node::Unknown(u) => {
                if let Some(found) = find_table_on_page(&u.children, target_id) {
                    return Some(found);
                }
            }
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
    None
}

fn find_flow_table_id_on_page<'a>(
    nodes: &'a [Node],
    source_table_id: &str,
    flow_id: &str,
) -> Option<&'a TableNode> {
    for node in nodes {
        match node {
            Node::Table(t) if t.id == source_table_id || t.flows.as_deref() == Some(flow_id) => {
                return Some(t);
            }
            Node::Frame(f) => {
                if let Some(found) =
                    find_flow_table_id_on_page(&f.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Group(g) => {
                if let Some(found) =
                    find_flow_table_id_on_page(&g.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Unknown(u) => {
                if let Some(found) =
                    find_flow_table_id_on_page(&u.children, source_table_id, flow_id)
                {
                    return Some(found);
                }
            }
            Node::Table(_)
            | Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Toc(_)
            | Node::Footnote(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
    None
}

/// Compute page/carried/running sums for all sum fields and `verify-total`
/// attributes across the document after table flow pagination.
pub(in crate::compile) fn compute_document_table_sums(
    doc: &Document,
    flows: &TableFlowAssignments,
    data: Option<&DataContext>,
    diagnostics: &mut Vec<Diagnostic>,
) -> TableSumMap {
    let mut reqs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut verify_targets: Vec<(String, String)> = Vec::new();
    let mut seen_flows: BTreeMap<String, (String, String)> = BTreeMap::new();
    for page in &doc.body.pages {
        collect_sum_requests(
            doc,
            &page.children,
            &mut reqs,
            &mut verify_targets,
            &mut seen_flows,
            diagnostics,
        );
    }
    if reqs.is_empty() && verify_targets.is_empty() {
        return BTreeMap::new();
    }

    let locale = doc.locale.as_deref().and_then(zenith_intl::resolve_locale);
    let numbers = super::util::resolve_doc_numbers(doc);
    let mut out: TableSumMap = BTreeMap::new();
    let mut raw_sums_by_table: BTreeMap<String, (String, Vec<SliceSums>)> = BTreeMap::new();

    for (table_id, col_str) in reqs {
        let Ok(col_idx) = col_str.parse::<usize>() else {
            diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!(
                    "table '{table_id}': invalid sum column {col_str:?} (expected 0-based index)"
                ),
                None,
                Some(table_id),
            ));
            continue;
        };
        let Some(source_table) = doc
            .body
            .pages
            .iter()
            .find_map(|p| find_table_on_page(&p.children, &table_id))
        else {
            diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!("sum field references unknown table '{table_id}'"),
                None,
                Some(table_id),
            ));
            continue;
        };
        let flow_id = source_table.flows.as_deref().unwrap_or("");
        let footer_rows = (source_table.footer_rows.unwrap_or(0) as usize).min(
            source_table
                .rows
                .len()
                .saturating_sub(source_table.header_rows.unwrap_or(0) as usize),
        );
        let show_footer_every =
            footer_rows > 0 && source_table.footer_show.as_deref() == Some("every");

        let mut page_indices: Vec<usize> = Vec::new();
        let mut slices: Vec<Vec<Option<BoundValue>>> = Vec::new();

        for (page_idx, page) in doc.body.pages.iter().enumerate() {
            let member = if flow_id.is_empty() {
                find_table_on_page(&page.children, &table_id)
            } else {
                find_flow_table_id_on_page(&page.children, &table_id, flow_id)
            };
            let Some(member_tbl) = member else {
                continue;
            };
            let (rows, hdr): (&[TableRow], usize) = match flows.get(&member_tbl.id) {
                Some(a) => (&a.rows, a.header_rows),
                None => (
                    &member_tbl.rows,
                    member_tbl.header_rows.unwrap_or(0) as usize,
                ),
            };
            let is_last_member = page_idx + 1 == doc.body.pages.len()
                || doc.body.pages[page_idx + 1..].iter().all(|p| {
                    if flow_id.is_empty() {
                        find_table_on_page(&p.children, &table_id).is_none()
                    } else {
                        find_flow_table_id_on_page(&p.children, &table_id, flow_id).is_none()
                    }
                });
            let ftr = if footer_rows > 0 && (show_footer_every || is_last_member) {
                footer_rows
            } else {
                0
            };
            let start = hdr.min(rows.len());
            let end = rows.len().saturating_sub(ftr).max(start);
            let mut slice_vals = Vec::with_capacity(end - start);
            for (r_idx, row) in rows[start..end].iter().enumerate() {
                match extract_row_data_ref(&table_id, &col_str, r_idx + 1, row, col_idx) {
                    Ok(r) => slice_vals.push(data.and_then(|d| lookup_bound_value(d, r))),
                    Err(d) => {
                        diagnostics.push(d);
                        slice_vals.push(None);
                    }
                }
            }
            page_indices.push(page_idx);
            slices.push(slice_vals);
        }

        match compute_slice_sums(&table_id, &col_str, &slices, None) {
            Ok(sums) => {
                let mut fmt_failed = false;
                for (page_idx, s) in page_indices.iter().zip(&sums) {
                    let (Ok(c), Ok(p), Ok(r)) = (
                        format_bound_value(&table_id, &col_str, &s.carried, locale, numbers),
                        format_bound_value(&table_id, &col_str, &s.page, locale, numbers),
                        format_bound_value(&table_id, &col_str, &s.running, locale, numbers),
                    ) else {
                        diagnostics.push(Diagnostic::error(
                            "table.sum_invalid_value",
                            format!("table '{table_id}' column '{col_str}': failed to format sum"),
                            None,
                            Some(table_id.clone()),
                        ));
                        fmt_failed = true;
                        break;
                    };
                    out.insert((table_id.clone(), col_str.clone(), *page_idx), (c, p, r));
                }
                if !fmt_failed {
                    raw_sums_by_table.entry(table_id).or_insert((col_str, sums));
                }
            }
            Err(d) => diagnostics.push(d),
        }
    }

    for (table_id, expected_path) in verify_targets {
        let Some(expected) = data.and_then(|d| lookup_bound_value(d, &expected_path)) else {
            diagnostics.push(Diagnostic::error(
                "table.verify_total_mismatch",
                format!(
                    "table '{table_id}': verify-total data-ref {expected_path:?} is missing or non-numeric"
                ),
                None,
                Some(table_id),
            ));
            continue;
        };
        if let Some((col_str, sums)) = raw_sums_by_table.get(&table_id)
            && let Err(d) = verify_total(&table_id, col_str, sums, &expected)
        {
            diagnostics.push(d);
        }
    }

    out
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
