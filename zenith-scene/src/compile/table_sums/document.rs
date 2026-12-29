//! Document-level table sum computation across paginated flow slices.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{DataContext, Diagnostic, Document, TableRow};

use super::collect::{
    collect_sum_requests, extract_row_data_ref, find_flow_table_id_on_page, find_table_on_page,
};
use super::format::{format_bound_value, lookup_bound_value};
use super::math::{BoundValue, SliceSums, compute_slice_sums, verify_total};
use crate::compile::field::TableSumMap;
use crate::compile::table_flow::TableFlowAssignments;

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
    let numbers = crate::compile::util::resolve_doc_numbers(doc);
    let mut out: TableSumMap = BTreeMap::new();
    let mut raw_sums_by_table: BTreeMap<String, (String, Vec<SliceSums>)> = BTreeMap::new();

    for (table_id, col_str) in reqs {
        let col_idx_opt = col_str.parse::<usize>().ok();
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
                if let Some((list_key, orig_idx)) = row.repeat_source.as_ref() {
                    let row_map = data
                        .and_then(|d| d.get_rows(list_key))
                        .and_then(|rs| rs.get(*orig_idx));
                    let field_key = col_str.as_str();
                    let val = row_map.and_then(|m| {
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
                        m.get(field_key)
                            .and_then(|raw| super::format::parse_bound_value(raw))
                    });
                    if val.is_none() {
                        diagnostics.push(Diagnostic::error(
                            "table.sum_invalid_value",
                            format!(
                                "table '{table_id}' field '{col_str}' repeated row {} (source index {orig_idx}) has missing or non-numeric bound data",
                                r_idx + 1
                            ),
                            row.source_span,
                            Some(table_id.clone()),
                        ));
                    }
                    slice_vals.push(val);
                    continue;
                }
                let Some(col_idx) = col_idx_opt else {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "table '{table_id}': field {col_str:?} requires repeated row {} to carry repeat_source",
                            r_idx + 1
                        ),
                        row.source_span,
                        Some(table_id.clone()),
                    ));
                    slice_vals.push(None);
                    continue;
                };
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
