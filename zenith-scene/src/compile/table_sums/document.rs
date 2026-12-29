//! Document-level table aggregate and `verify` computation across pages.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{AggregateOp, DataContext, Diagnostic, Document, GroupRowKind, TableRow};

use super::collect::{
    CollectedAggregates, collect_aggregates, find_flow_table_on_page, find_table_on_page,
};
use super::format::{format_bound_value, lookup_bound_value, parse_bound_value};
use super::math::{BoundValue, SliceAggregate, compute_slice_aggregates, verify_aggregate_total};
use crate::compile::field::{TableGroupSumMap, TableSumMap};
use crate::compile::table_flow::TableFlowAssignments;

fn read_record_field(
    data: Option<&DataContext>,
    list_key: &str,
    orig_idx: usize,
    field_key: &str,
) -> Option<BoundValue> {
    let m = data?.get_rows(list_key)?.get(orig_idx)?;
    if let (Some(minor_s), Some(cur)) = (
        m.get(&format!("{field_key}.amount_minor")),
        m.get(&format!("{field_key}.currency")),
    ) {
        let minor = minor_s.parse::<i128>().ok()?;
        if cur.len() == 3 && cur.bytes().all(|b| b.is_ascii_uppercase()) {
            return Some(BoundValue::Money {
                minor,
                currency: cur.to_owned(),
            });
        }
    }
    m.get(field_key).and_then(|raw| parse_bound_value(raw))
}

/// Compute all declared table aggregates and check every declared `verify`
/// rule across the document after table pagination.
///
/// Standalone `verify` rules run even when no `field type="aggregate"`
/// displays the aggregate. Diagnostics never include monetary/data values.
pub(in crate::compile) fn compute_document_table_sums(
    doc: &Document,
    flows: &TableFlowAssignments,
    data: Option<&DataContext>,
    diagnostics: &mut Vec<Diagnostic>,
) -> (TableSumMap, TableGroupSumMap) {
    let mut collected = CollectedAggregates::default();
    let mut master_pages: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (page_idx, page) in doc.body.pages.iter().enumerate() {
        collect_aggregates(
            doc,
            page_idx,
            None,
            &page.children,
            &mut collected,
            diagnostics,
        );
        if let Some(mid) = page.master.as_deref()
            && let Some(master) = doc.masters.iter().find(|m| m.id == mid)
        {
            master_pages
                .entry(mid.to_owned())
                .or_default()
                .push(page_idx);
            collect_aggregates(
                doc,
                page_idx,
                Some(mid),
                &master.children,
                &mut collected,
                diagnostics,
            );
        }
    }
    if collected.aggregates.is_empty()
        && collected.verifies.is_empty()
        && collected.field_refs.is_empty()
    {
        return (BTreeMap::new(), BTreeMap::new());
    }

    // Without a DataContext, keep all declaration/name/target checks and skip
    // row-level sum/verify calculation (`data.no_context` advisory suffices).
    // Delivery mode still refuses missing data before/at render time.
    if data.is_none() {
        check_field_refs(doc, &collected, &master_pages, None, diagnostics);
        return (BTreeMap::new(), BTreeMap::new());
    }

    let locale = doc.locale.as_deref().and_then(zenith_intl::resolve_locale);
    let numbers = crate::compile::util::resolve_doc_numbers(doc);
    let mut out: TableSumMap = BTreeMap::new();
    let mut group_out: TableGroupSumMap = BTreeMap::new();
    let mut raw_by_key: BTreeMap<(String, String), Vec<SliceAggregate>> = BTreeMap::new();

    for ((table_id, agg_id), agg) in &collected.aggregates {
        let Some(source_table) = doc
            .body
            .pages
            .iter()
            .find_map(|p| find_table_on_page(&p.children, table_id))
        else {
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
        let mut group_slices: BTreeMap<usize, Vec<Option<BoundValue>>> = BTreeMap::new();

        for (page_idx, page) in doc.body.pages.iter().enumerate() {
            let member = if flow_id.is_empty() {
                find_table_on_page(&page.children, table_id)
            } else {
                find_flow_table_on_page(&page.children, table_id, flow_id)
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
                        find_table_on_page(&p.children, table_id).is_none()
                    } else {
                        find_flow_table_on_page(&p.children, table_id, flow_id).is_none()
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
                // Group header/footer rows are not records: skip them without
                // including them in page/running/brought-forward/verify.
                if let Some(gs) = row.group_source.as_ref()
                    && matches!(gs.kind, GroupRowKind::Header | GroupRowKind::Footer)
                {
                    continue;
                }
                // Every body row in a table with aggregates (including op="count")
                // must come from `row repeat`.
                let Some((list_key, orig_idx)) = row.repeat_source.as_ref() else {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "table '{table_id}' aggregate '{agg_id}': body row {} is not from row repeat",
                            r_idx + 1
                        ),
                        row.source_span,
                        Some(table_id.to_owned()),
                    ));
                    slice_vals.push(None);
                    continue;
                };
                let val = match agg.op {
                    AggregateOp::Count => Some(BoundValue::Decimal {
                        scaled: 1,
                        scale: 0,
                    }),
                    AggregateOp::Sum
                    | AggregateOp::First
                    | AggregateOp::Last
                    | AggregateOp::Min
                    | AggregateOp::Max => {
                        let Some(field_name) = agg.field.as_deref() else {
                            slice_vals.push(None);
                            continue;
                        };
                        let v = read_record_field(data, list_key, *orig_idx, field_name);
                        if v.is_none() {
                            diagnostics.push(Diagnostic::error(
                                "table.sum_invalid_value",
                                format!(
                                    "table '{table_id}' aggregate '{agg_id}': field '{field_name}' at row index {orig_idx} is missing or non-numeric"
                                ),
                                row.source_span,
                                Some(table_id.to_owned()),
                            ));
                        }
                        v
                    }
                };
                if let Some(gs) = row.group_source.as_ref()
                    && gs.kind == GroupRowKind::Record
                {
                    group_slices
                        .entry(gs.group_index)
                        .or_default()
                        .push(val.clone());
                }
                slice_vals.push(val);
            }
            page_indices.push(page_idx);
            slices.push(slice_vals);
        }

        if slices.iter().all(Vec::is_empty) {
            match agg.op {
                AggregateOp::Sum => {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "table '{table_id}' aggregate '{agg_id}': cannot sum empty list without a known currency"
                        ),
                        agg.source_span,
                        Some(table_id.to_owned()),
                    ));
                    continue;
                }
                AggregateOp::First | AggregateOp::Last | AggregateOp::Min | AggregateOp::Max => {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "table '{table_id}' aggregate '{agg_id}': op=\"{}\" has no value for an empty list",
                            agg.op.as_str()
                        ),
                        agg.source_span,
                        Some(table_id.to_owned()),
                    ));
                    continue;
                }
                AggregateOp::Count => {}
            }
        }
        match compute_slice_aggregates(agg.op, table_id, agg_id, &slices, None) {
            Ok(aggs) => {
                let mut fmt_ok = true;
                let fmt_opt = |v: Option<&BoundValue>| -> Result<Option<String>, Diagnostic> {
                    match v {
                        Some(val) => {
                            format_bound_value(table_id, agg_id, val, locale, numbers).map(Some)
                        }
                        None => Ok(None),
                    }
                };
                for (page_idx, s) in page_indices.iter().zip(&aggs) {
                    let (Ok(bf), Ok(p), Ok(r)) = (
                        fmt_opt(s.carried.as_ref()),
                        fmt_opt(s.page.as_ref()),
                        fmt_opt(s.running.as_ref()),
                    ) else {
                        diagnostics.push(Diagnostic::error(
                            "table.sum_invalid_value",
                            format!(
                                "table '{table_id}' aggregate '{agg_id}': failed to format result"
                            ),
                            agg.source_span,
                            Some(table_id.to_owned()),
                        ));
                        fmt_ok = false;
                        break;
                    };
                    out.insert(
                        (table_id.to_owned(), agg_id.to_owned(), *page_idx),
                        (bf, p, r),
                    );
                }
                if fmt_ok {
                    raw_by_key.insert((table_id.to_owned(), agg_id.to_owned()), aggs);
                    for (gidx, gvals) in group_slices {
                        match compute_slice_aggregates(agg.op, table_id, agg_id, &[gvals], None) {
                            Ok(gaggs) => {
                                if let Some(val) = gaggs.first().and_then(|s| s.page.as_ref()) {
                                    match format_bound_value(table_id, agg_id, val, locale, numbers)
                                    {
                                        Ok(formatted) => {
                                            group_out.insert(
                                                (table_id.to_owned(), agg_id.to_owned(), gidx),
                                                formatted,
                                            );
                                        }
                                        Err(_) => diagnostics.push(Diagnostic::error(
                                            "table.sum_invalid_value",
                                            format!(
                                                "table '{table_id}' aggregate '{agg_id}': failed to format group result"
                                            ),
                                            agg.source_span,
                                            Some(table_id.to_owned()),
                                        )),
                                    }
                                }
                            }
                            Err(d) => diagnostics.push(d),
                        }
                    }
                }
            }
            Err(d) => diagnostics.push(d),
        }
    }

    // Check EVERY declared verify rule (including standalone verifies with no
    // displayed field, and multiple verifies on the same table).
    for (table_id, v) in &collected.verifies {
        let key = (table_id.clone(), v.aggregate.clone());
        let Some(sums) = raw_by_key.get(&key) else {
            diagnostics.push(Diagnostic::error(
                "table.verify_total_mismatch",
                format!(
                    "table '{table_id}': verify references unknown or failed aggregate '{}'",
                    v.aggregate
                ),
                v.source_span,
                Some(table_id.clone()),
            ));
            continue;
        };
        let Some(expected) = data.and_then(|d| lookup_bound_value(d, &v.expected)) else {
            diagnostics.push(Diagnostic::error(
                "table.verify_total_mismatch",
                format!(
                    "table '{table_id}' aggregate '{}': expected field '{}' is missing or non-numeric",
                    v.aggregate, v.expected
                ),
                v.source_span,
                Some(table_id.clone()),
            ));
            continue;
        };
        let op = collected
            .aggregates
            .get(&key)
            .map(|a| a.op)
            .unwrap_or(AggregateOp::Sum);
        if let Err(d) = verify_aggregate_total(op, table_id, &v.aggregate, sums, &expected) {
            diagnostics.push(d);
        }
    }

    check_field_refs(doc, &collected, &master_pages, Some(&out), diagnostics);
    (out, group_out)
}

fn check_field_refs(
    doc: &Document,
    collected: &CollectedAggregates,
    master_pages: &BTreeMap<String, Vec<usize>>,
    computed: Option<&TableSumMap>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut emitted_master_err: BTreeSet<(String, String, String, String)> = BTreeSet::new();
    let mut emitted_absent_field: BTreeSet<String> = BTreeSet::new();

    for fref in &collected.field_refs {
        let key = (fref.table_id.clone(), fref.agg_id.clone());
        let loc = match fref.master_id.as_deref() {
            Some(mid) => format!("master '{mid}' field '{}'", fref.field_id),
            None => format!("field '{}'", fref.field_id),
        };

        if !collected.aggregates.contains_key(&key) {
            if let Some(mid) = fref.master_id.as_deref() {
                let dkey = (
                    mid.to_owned(),
                    fref.field_id.clone(),
                    fref.table_id.clone(),
                    fref.agg_id.clone(),
                );
                if !emitted_master_err.insert(dkey) {
                    continue;
                }
            }
            diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!(
                    "{loc}: table '{}' does not declare aggregate '{}'",
                    fref.table_id, fref.agg_id
                ),
                fref.span,
                Some(fref.field_id.clone()),
            ));
            continue;
        }
        if fref.scope.as_deref() == Some("group") {
            let in_own_group_row = fref.master_id.is_none()
                && fref.in_group_row_table.as_deref() == Some(&fref.table_id);
            if !in_own_group_row {
                diagnostics.push(Diagnostic::error(
                    "table.sum_invalid_value",
                    format!(
                        "{loc}: scope \"group\" is only valid inside a group-header or group-footer row of table '{}'",
                        fref.table_id
                    ),
                    fref.span,
                    Some(fref.field_id.clone()),
                ));
            }
            continue;
        }

        // Known aggregate: check whether the table is present on this page.
        let on_page = match computed {
            Some(out) => {
                out.contains_key(&(fref.table_id.clone(), fref.agg_id.clone(), fref.page_idx))
            }
            None => doc
                .body
                .pages
                .get(fref.page_idx)
                .is_some_and(|p| find_table_on_page(&p.children, &fref.table_id).is_some()),
        };
        if on_page {
            if let Some(out) = computed
                && let Some((bf, p, r)) =
                    out.get(&(fref.table_id.clone(), fref.agg_id.clone(), fref.page_idx))
            {
                let scope_missing = match fref.scope.as_deref() {
                    Some("brought-forward") => bf.is_none(),
                    Some("page") => p.is_none(),
                    Some("running") => r.is_none(),
                    _ => false,
                };
                if scope_missing && emitted_absent_field.insert(fref.field_id.clone()) {
                    diagnostics.push(Diagnostic::advisory(
                        "table.aggregate_absent_on_page",
                        format!(
                            "{loc}: aggregate '{}.{}' has no value on this page",
                            fref.table_id, fref.agg_id
                        ),
                        fref.span,
                        Some(fref.field_id.clone()),
                    ));
                }
            }
            continue;
        }

        if let Some(mid) = fref.master_id.as_deref() {
            let any_page_has_table =
                master_pages.get(mid).is_some_and(|pages| {
                    pages.iter().any(|&pidx| match computed {
                        Some(out) => {
                            out.contains_key(&(fref.table_id.clone(), fref.agg_id.clone(), pidx))
                        }
                        None => doc.body.pages.get(pidx).is_some_and(|p| {
                            find_table_on_page(&p.children, &fref.table_id).is_some()
                        }),
                    })
                });
            let dkey = (
                mid.to_owned(),
                fref.field_id.clone(),
                fref.table_id.clone(),
                fref.agg_id.clone(),
            );
            if !any_page_has_table {
                if emitted_master_err.insert(dkey) {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "{loc}: table '{}' does not appear on any page using master '{mid}'",
                            fref.table_id
                        ),
                        fref.span,
                        Some(fref.field_id.clone()),
                    ));
                }
            } else if emitted_absent_field.insert(fref.field_id.clone()) {
                diagnostics.push(Diagnostic::advisory(
                    "table.aggregate_absent_on_page",
                    format!("{loc}: skipped on pages without table '{}'", fref.table_id),
                    fref.span,
                    Some(fref.field_id.clone()),
                ));
            }
        } else {
            diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!(
                    "{loc}: aggregate '{}.{}' is not available on page {}",
                    fref.table_id,
                    fref.agg_id,
                    fref.page_idx + 1
                ),
                fref.span,
                Some(fref.field_id.clone()),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::math::{compute_slice_sums, verify_total};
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
        // P0 #4: diagnostics must NEVER print monetary amounts.
        assert!(!err.message.contains("1100"));
        assert!(!err.message.contains("1099"));
    }

    #[test]
    fn exact_plain_decimal_sums_for_hours_and_quantities() {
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
        let big = 9_007_199_254_740_993i128;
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

    #[test]
    fn first_last_min_max_across_slices_with_empty_middle_and_negatives() {
        let slices = vec![
            vec![money(250, "EUR"), money(-100, "EUR"), money(500, "EUR")],
            vec![],
            vec![money(-400, "EUR"), money(150, "EUR")],
            vec![money(900, "EUR"), money(300, "EUR")],
        ];
        let m = |minor: i128| {
            Some(BoundValue::Money {
                minor,
                currency: "EUR".to_owned(),
            })
        };

        let first =
            compute_slice_aggregates(AggregateOp::First, "tbl", "amt", &slices, None).unwrap();
        assert_eq!(
            first[0],
            SliceAggregate {
                carried: None,
                page: m(250),
                running: m(250)
            }
        );
        assert_eq!(
            first[1],
            SliceAggregate {
                carried: m(250),
                page: None,
                running: m(250)
            }
        );
        assert_eq!(
            first[2],
            SliceAggregate {
                carried: m(250),
                page: m(-400),
                running: m(250)
            }
        );
        assert_eq!(
            first[3],
            SliceAggregate {
                carried: m(250),
                page: m(900),
                running: m(250)
            }
        );

        let last =
            compute_slice_aggregates(AggregateOp::Last, "tbl", "amt", &slices, None).unwrap();
        assert_eq!(
            last[0],
            SliceAggregate {
                carried: None,
                page: m(500),
                running: m(500)
            }
        );
        assert_eq!(
            last[1],
            SliceAggregate {
                carried: m(500),
                page: None,
                running: m(500)
            }
        );
        assert_eq!(
            last[2],
            SliceAggregate {
                carried: m(500),
                page: m(150),
                running: m(150)
            }
        );
        assert_eq!(
            last[3],
            SliceAggregate {
                carried: m(150),
                page: m(300),
                running: m(300)
            }
        );

        let min = compute_slice_aggregates(AggregateOp::Min, "tbl", "amt", &slices, None).unwrap();
        assert_eq!(
            min[0],
            SliceAggregate {
                carried: None,
                page: m(-100),
                running: m(-100)
            }
        );
        assert_eq!(
            min[1],
            SliceAggregate {
                carried: m(-100),
                page: None,
                running: m(-100)
            }
        );
        assert_eq!(
            min[2],
            SliceAggregate {
                carried: m(-100),
                page: m(-400),
                running: m(-400)
            }
        );
        assert_eq!(
            min[3],
            SliceAggregate {
                carried: m(-400),
                page: m(300),
                running: m(-400)
            }
        );

        let max = compute_slice_aggregates(AggregateOp::Max, "tbl", "amt", &slices, None).unwrap();
        assert_eq!(
            max[0],
            SliceAggregate {
                carried: None,
                page: m(500),
                running: m(500)
            }
        );
        assert_eq!(
            max[1],
            SliceAggregate {
                carried: m(500),
                page: None,
                running: m(500)
            }
        );
        assert_eq!(
            max[2],
            SliceAggregate {
                carried: m(500),
                page: m(150),
                running: m(500)
            }
        );
        assert_eq!(
            max[3],
            SliceAggregate {
                carried: m(500),
                page: m(900),
                running: m(900)
            }
        );

        for (op, agg, expected) in [
            (AggregateOp::First, &first, 250),
            (AggregateOp::Last, &last, 300),
            (AggregateOp::Min, &min, -400),
            (AggregateOp::Max, &max, 900),
        ] {
            verify_aggregate_total(
                op,
                "tbl",
                "amt",
                agg,
                &BoundValue::Money {
                    minor: expected,
                    currency: "EUR".to_owned(),
                },
            )
            .unwrap();
            let err = verify_aggregate_total(
                op,
                "tbl",
                "amt",
                agg,
                &BoundValue::Money {
                    minor: expected + 1,
                    currency: "EUR".to_owned(),
                },
            )
            .unwrap_err();
            assert_eq!(err.code, "table.verify_total_mismatch");
            assert!(!err.message.contains(&expected.to_string()));
        }
    }

    #[test]
    fn first_last_min_max_beyond_f64_precision() {
        let a = 9_007_199_254_740_992i128;
        let b = 9_007_199_254_740_993i128;
        let c = 9_007_199_254_740_995i128;
        let slices = vec![vec![dec(b, 2), dec(a, 2), dec(c, 2)]];
        let min = compute_slice_aggregates(AggregateOp::Min, "tbl", "q", &slices, None).unwrap();
        let max = compute_slice_aggregates(AggregateOp::Max, "tbl", "q", &slices, None).unwrap();
        let first =
            compute_slice_aggregates(AggregateOp::First, "tbl", "q", &slices, None).unwrap();
        let last = compute_slice_aggregates(AggregateOp::Last, "tbl", "q", &slices, None).unwrap();
        assert_eq!(
            min[0].running,
            Some(BoundValue::Decimal {
                scaled: a,
                scale: 2
            })
        );
        assert_eq!(
            max[0].running,
            Some(BoundValue::Decimal {
                scaled: c,
                scale: 2
            })
        );
        assert_eq!(
            first[0].running,
            Some(BoundValue::Decimal {
                scaled: b,
                scale: 2
            })
        );
        assert_eq!(
            last[0].running,
            Some(BoundValue::Decimal {
                scaled: c,
                scale: 2
            })
        );
    }

    #[test]
    fn first_last_min_max_reject_mixed_kinds_and_mid_column_invalid() {
        for op in [
            AggregateOp::First,
            AggregateOp::Last,
            AggregateOp::Min,
            AggregateOp::Max,
        ] {
            let mixed_kind = vec![vec![money(100, "MYR"), dec(100, 2)]];
            assert_eq!(
                compute_slice_aggregates(op, "tbl", "col", &mixed_kind, None)
                    .unwrap_err()
                    .code,
                "table.sum_mixed_kind"
            );
            let mixed_cur = vec![vec![money(100, "MYR"), money(100, "USD")]];
            assert_eq!(
                compute_slice_aggregates(op, "tbl", "col", &mixed_cur, None)
                    .unwrap_err()
                    .code,
                "table.sum_mixed_currency"
            );
            let mixed_scale = vec![vec![dec(100, 2), dec(10, 1)]];
            assert_eq!(
                compute_slice_aggregates(op, "tbl", "col", &mixed_scale, None)
                    .unwrap_err()
                    .code,
                "table.sum_mixed_scale"
            );
            let mid_missing = vec![
                vec![money(10, "MYR")],
                vec![money(20, "MYR"), None, money(30, "MYR")],
                vec![money(40, "MYR")],
            ];
            assert_eq!(
                compute_slice_aggregates(op, "tbl", "col", &mid_missing, None)
                    .unwrap_err()
                    .code,
                "table.sum_invalid_value"
            );
        }
    }
}
