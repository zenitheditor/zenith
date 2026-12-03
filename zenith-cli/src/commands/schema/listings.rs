//! The node/op/token catalog listing surfaces of `zenith schema`.

use zenith_core::schema as core_schema;
use zenith_tx::schema as tx_schema;

use crate::commands::serialize_pretty;
use crate::json_types::{
    SchemaAttr, SchemaNodeContent, SchemaNodeDetail, SchemaNodeEntry, SchemaNodeOutput,
    SchemaNodesOutput, SchemaOpDetail, SchemaOpEntry, SchemaOpFieldEntry, SchemaOpOutput,
    SchemaOpsOutput, SchemaOverviewOutput, SchemaTokenDetail, SchemaTokenEntry, SchemaTokenOutput,
    SchemaTokensOutput,
};

use super::common::{brief, fold_families, format_attr_table};

/// Bare `zenith schema`: short overview with counts and drill-in hints.
///
/// Returns `(stdout, exit_code)`.
pub fn overview(json: bool) -> (String, u8) {
    let node_count = core_schema::node_kinds().len();
    let op_count = tx_schema::op_names().len();
    let token_type_count = core_schema::token_types().len();

    if json {
        let out = SchemaOverviewOutput {
            schema: "zenith-schema-v1",
            node_kinds: node_count,
            tx_ops: op_count,
            token_types: token_type_count,
        };
        (serialize_pretty(&out), 0)
    } else {
        let diag_count = core_schema::diagnostic_codes().len();
        let text = format!(
            "Zenith schema — {node_count} node kinds, {op_count} tx ops, \
             {token_type_count} token types, 11 non-node surfaces, \
             {diag_count} diagnostic codes\n\n\
             To write a document, read `zenith schema write` first: a working example, the layout rules, and the common attributes in one page.\n\n\
             Drill in:\n  \
             zenith schema write              # example + rules + common attributes\n  \
             zenith schema nodes              # list all node kinds\n  \
             zenith schema node <kind>        # attributes for one kind\n  \
             zenith schema ops                # list all tx ops\n  \
             zenith schema op <name>          # fields + example for one op\n  \
             zenith schema tokens             # list all token types\n  \
             zenith schema token <type>       # value form + children + example for one type\n  \
             zenith schema page               # page declaration attributes\n  \
             zenith schema asset              # asset declaration attributes\n  \
             zenith schema document           # document root attributes\n  \
             zenith schema ports              # ports block + port entry structure\n  \
             zenith schema motion             # transitions, build steps, morph, camera, video pacing\n  \
             zenith schema variant            # variants block + override entry structure\n  \
             zenith schema diagnostics        # diagnostic-policy verbs + codes\n  \
             zenith schema brand              # brand-contract block (allowed colors/fonts/weights)\n  \
             zenith schema block              # block role declaration: vocab, props, scopes\n  \
             zenith schema style              # styles block: recognized keys + tx ops\n  \
             zenith schema defaults           # per-kind default styles (document / page)\n\n\
             Start from a finished layout instead of a blank page: \
             `zenith new <path> --starter <kind>` (see `zenith new --help` for the kinds).\n\n\
             Attribute types, required-ness, and valid values are enforced by \
             `zenith validate`."
        );
        (text, 0)
    }
}

/// `zenith schema nodes`: list all node kinds with their summaries.
///
/// Returns `(stdout, exit_code)`.
pub fn nodes(json: bool) -> (String, u8) {
    let kinds = core_schema::node_kinds();

    if json {
        let entries: Vec<SchemaNodeEntry> = kinds
            .iter()
            .map(|&kind| SchemaNodeEntry {
                kind: kind.to_owned(),
                // node_summary is always Some for every kind in node_kinds().
                summary: core_schema::node_summary(kind).unwrap_or("").to_owned(),
            })
            .collect();
        let out = SchemaNodesOutput {
            schema: "zenith-schema-v1",
            nodes: entries,
        };
        (serialize_pretty(&out), 0)
    } else {
        let mut text = String::from("node kinds:\n");
        for &kind in kinds {
            let summary = core_schema::node_summary(kind).unwrap_or("");
            text.push_str(&format!("  {kind:<12}  {summary}\n"));
        }
        (text.trim_end().to_owned(), 0)
    }
}

/// `zenith schema node <kind>`: detail for one node kind.
///
/// Returns `(stdout, exit_code)`. On unknown kind, exit_code is 1 and stdout
/// contains the error message (suitable for printing via the normal `println!`
/// path so the caller need not special-case stderr).
pub fn node_detail(kind: &str, json: bool) -> (String, u8) {
    node_detail_with(kind, json, true)
}

/// Characters of summary and content prose a node prints before `--notes`.
const BRIEF_PROSE: usize = 600;

/// [`node_detail`] with control over the prose. Human output without `notes`
/// folds attribute families and cuts long prose at a sentence, with a line
/// naming `--notes`. JSON is always whole.
pub fn node_detail_with(kind: &str, json: bool, notes: bool) -> (String, u8) {
    let summary = match core_schema::node_summary(kind) {
        Some(s) => s,
        None => {
            let valid = core_schema::node_kinds().join(", ");
            // Provide a targeted hint for the two most-common near-misses.
            let hint = match kind {
                "override" | "variant" => {
                    "\nhint: 'override' and 'variant' are not node kinds — \
                     see `zenith schema variant` for the variants block and override entry."
                }
                _ => "",
            };
            let msg = format!("error: unknown node kind '{kind}'\nvalid kinds: {valid}{hint}");
            return (msg, 1);
        }
    };

    let attrs: Vec<SchemaAttr> = core_schema::node_attributes(kind)
        .iter()
        .map(|&a| SchemaAttr {
            name: a.to_owned(),
            ty: core_schema::attribute_type_for_kind(kind, a).to_owned(),
            default: core_schema::attribute_default(kind, a).map(str::to_owned),
        })
        .collect();

    let content_desc = core_schema::node_content(kind);
    let example = core_schema::node_example(kind);

    if json {
        let content = content_desc.map(|d| SchemaNodeContent {
            description: d.description.to_owned(),
            example: d.example.to_owned(),
        });
        let out = SchemaNodeOutput {
            schema: "zenith-schema-v1",
            node: SchemaNodeDetail {
                kind: kind.to_owned(),
                summary: summary.to_owned(),
                attributes: attrs,
                example: example.map(str::to_owned),
                content,
            },
        };
        (serialize_pretty(&out), 0)
    } else {
        let shorten = |prose: &str| {
            if notes {
                (prose.to_owned(), false)
            } else {
                brief(prose, BRIEF_PROSE)
            }
        };
        let (summary_text, summary_cut) = shorten(summary);
        let mut text = format!("{kind}: {summary_text}\n");
        let attrs = if notes { attrs } else { fold_families(attrs) };
        if attrs.is_empty() {
            text.push_str("  (no fixed attribute list)\n");
        } else {
            text.push_str("Attributes:\n");
            text.push_str(&format_attr_table(&attrs));
        }
        let mut content_cut = false;
        if let Some(d) = content_desc {
            let (prose, cut) = shorten(d.description);
            content_cut = cut;
            text.push_str("\nContent:\n");
            text.push_str(&format!("  {prose}\n"));
            text.push_str("  Example:\n");
            for line in d.example.lines() {
                text.push_str(&format!("    {line}\n"));
            }
        }
        if let Some(ex) = example {
            text.push_str("\nExample:\n");
            for line in ex.lines() {
                text.push_str(&format!("  {line}\n"));
            }
        }
        if summary_cut || content_cut {
            text.push_str(&format!(
                "\nShortened: `zenith schema node {kind} --notes` prints the full text and every attribute row.\n"
            ));
        }
        text.push_str(
            "\nNote: required-ness and full valid values are enforced by\n\
             `zenith validate` (the authoritative diagnostic loop).",
        );
        (text.trim_end().to_owned(), 0)
    }
}

/// `zenith schema ops`: list all tx ops with their summaries.
///
/// Returns `(stdout, exit_code)`.
pub fn ops(json: bool) -> (String, u8) {
    let names = tx_schema::op_names();

    if json {
        let entries: Vec<SchemaOpEntry> = names
            .iter()
            .map(|&name| SchemaOpEntry {
                op: name.to_owned(),
                summary: tx_schema::op_summary(name).unwrap_or("").to_owned(),
            })
            .collect();
        let out = SchemaOpsOutput {
            schema: "zenith-schema-v1",
            ops: entries,
        };
        (serialize_pretty(&out), 0)
    } else {
        let mut text = String::from("tx ops:\n");
        for &name in names {
            let summary = first_sentence(tx_schema::op_summary(name).unwrap_or(""));
            text.push_str(&format!("  {name:<24}  {summary}\n"));
        }
        text.push_str(
            "\n`zenith schema op <name>` prints the full summary, the fields, and an example.",
        );
        (text, 0)
    }
}

/// The first sentence of an op summary, with its period. The op list shows
/// only this; `zenith schema op <name>` prints the rest.
fn first_sentence(summary: &str) -> &str {
    match summary.find(". ") {
        Some(end) => summary.get(..=end).unwrap_or(summary),
        None => summary,
    }
}

/// The error for an unknown op name: the closest ops by shared words in their
/// names (weight 3) and summaries (weight 1), or every op when none match.
fn unknown_op_message(name: &str) -> String {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_ascii_alphanumeric())
            .map(str::to_ascii_lowercase)
            .filter(|w| w.len() > 2 && w != "tx" && w != "op")
            .collect()
    };
    let query = words(name);
    let mut scored: Vec<(usize, &str)> = tx_schema::op_names()
        .iter()
        .map(|&op| {
            let in_name = words(op);
            let in_summary = words(tx_schema::op_summary(op).unwrap_or(""));
            let score: usize = query
                .iter()
                .map(|q| {
                    3 * in_name.iter().filter(|w| w.starts_with(q.as_str())).count()
                        + in_summary
                            .iter()
                            .filter(|w| w.starts_with(q.as_str()))
                            .count()
                })
                .sum();
            (score, op)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    // Highest score first; equal scores keep the catalog order.
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    if scored.is_empty() {
        let valid = tx_schema::op_names().join(", ");
        return format!("error: unknown op '{name}'\nvalid ops: {valid}");
    }
    let mut msg = format!("error: unknown op '{name}'\nclosest ops:\n");
    for (_, op) in scored.iter().take(12) {
        let summary = first_sentence(tx_schema::op_summary(op).unwrap_or(""));
        msg.push_str(&format!("  {op:<24}  {summary}\n"));
    }
    msg.push_str("run `zenith schema ops` for every op");
    msg
}

/// `zenith schema op <name>`: full detail for one tx op (summary + fields + example).
///
/// Returns `(stdout, exit_code)`. On unknown name, exit_code is 1.
pub fn op_detail(name: &str, json: bool) -> (String, u8) {
    let summary = match tx_schema::op_summary(name) {
        Some(s) => s,
        None => return (unknown_op_message(name), 1),
    };

    // op_fields and op_example are always Some when op_summary is Some
    // (enforced by the drift-guard tests in zenith-tx).
    let fields = tx_schema::op_fields(name).unwrap_or(&[]);
    let example = tx_schema::op_example(name).unwrap_or("");

    if json {
        let field_entries: Vec<SchemaOpFieldEntry> = fields
            .iter()
            .map(|f| SchemaOpFieldEntry {
                name: f.name.to_owned(),
                ty: f.ty.to_owned(),
                required: f.required,
            })
            .collect();
        let out = SchemaOpOutput {
            schema: "zenith-schema-v1",
            op: SchemaOpDetail {
                op: name.to_owned(),
                summary: summary.to_owned(),
                fields: field_entries,
                example: example.to_owned(),
            },
        };
        (serialize_pretty(&out), 0)
    } else {
        let mut text = format!("{name}: {summary}\n");
        if fields.is_empty() {
            text.push_str("\nFields: (none — this op carries no fields beyond the \"op\" tag)\n");
        } else {
            text.push_str("\nFields:\n");
            let rows: Vec<(&str, &str, bool)> =
                fields.iter().map(|f| (f.name, f.ty, f.required)).collect();
            for (name, ty, required, also) in fold_field_families(&rows) {
                let req = if required { ", required" } else { "" };
                let also = if also.is_empty() {
                    String::new()
                } else {
                    format!(" (also {})", also.join(", "))
                };
                text.push_str(&format!("  {name:<20}  ({ty}{req}){also}\n"));
            }
        }
        text.push_str(&format!("\nExample:\n  {example}"));
        (text, 0)
    }
}

/// Side and axis suffixes of an op field family such as `padding_x`.
const FIELD_SUFFIXES: [&str; 6] = ["x", "y", "top", "right", "bottom", "left"];

/// A field row with the family members it folds: `(name, type, required,
/// members)`.
type FieldRow<'a> = (&'a str, &'a str, bool, Vec<&'a str>);

/// Fold `padding_x`, `padding_top`, and the other members of a field family
/// into the `padding` row when their type and required-ness match. Order and
/// every other row stay as they were.
fn fold_field_families<'a>(rows: &[(&'a str, &'a str, bool)]) -> Vec<FieldRow<'a>> {
    let base_of = |name: &str| -> Option<(&'a str, &'a str, bool)> {
        FIELD_SUFFIXES.iter().find_map(|suffix| {
            let base = name.strip_suffix(suffix)?.strip_suffix('_')?;
            rows.iter().find(|r| r.0 == base).copied()
        })
    };
    let folds = |row: &(&str, &str, bool)| {
        base_of(row.0).is_some_and(|base| base.1 == row.1 && base.2 == row.2)
    };
    rows.iter()
        .filter(|row| !folds(row))
        .map(|&(name, ty, required)| {
            let members: Vec<&str> = rows
                .iter()
                .filter(|row| folds(row) && base_of(row.0).is_some_and(|b| b.0 == name))
                .map(|row| row.0)
                .collect();
            (name, ty, required, members)
        })
        .collect()
}

// ── Token type formatters ─────────────────────────────────────────────────────

/// `zenith schema tokens`: list all token types with their summaries.
///
/// Returns `(stdout, exit_code)`.
pub fn tokens(json: bool) -> (String, u8) {
    let types = core_schema::token_types();

    if json {
        let entries: Vec<SchemaTokenEntry> = types
            .iter()
            .map(|&ty| SchemaTokenEntry {
                ty: ty.to_owned(),
                // token_type_summary is always Some for every type in token_types().
                summary: core_schema::token_type_summary(ty).unwrap_or("").to_owned(),
            })
            .collect();
        let out = SchemaTokensOutput {
            schema: "zenith-schema-v1",
            token_types: entries,
        };
        (serialize_pretty(&out), 0)
    } else {
        let mut text = String::from("token types:\n");
        for &ty in types {
            let summary = core_schema::token_type_summary(ty).unwrap_or("");
            text.push_str(&format!("  {ty:<12}  {summary}\n"));
        }
        (text.trim_end().to_owned(), 0)
    }
}

/// `zenith schema token <type>`: full detail for one token type.
///
/// Returns `(stdout, exit_code)`. On unknown type, exit_code is 1 and stdout
/// contains the error message.
pub fn token_detail(ty: &str, json: bool) -> (String, u8) {
    let desc = match core_schema::token_type_descriptor(ty) {
        Some(d) => d,
        None => {
            let valid = core_schema::token_types().join(", ");
            let msg = format!("error: unknown token type '{ty}'\nvalid types: {valid}");
            return (msg, 1);
        }
    };

    if json {
        let out = SchemaTokenOutput {
            schema: "zenith-schema-v1",
            token: SchemaTokenDetail {
                ty: desc.type_name.to_owned(),
                summary: desc.summary.to_owned(),
                value_form: desc.value_form.to_owned(),
                child_nodes: desc.child_nodes.to_owned(),
                example: desc.example.to_owned(),
            },
        };
        (serialize_pretty(&out), 0)
    } else {
        let mut text = format!("{}: {}\n", desc.type_name, desc.summary);
        if !desc.value_form.is_empty() {
            text.push_str(&format!("\nValue form:\n  {}\n", desc.value_form));
        }
        if !desc.child_nodes.is_empty() {
            text.push_str(&format!("\nChild nodes:\n  {}\n", desc.child_nodes));
        }
        text.push_str(&format!(
            "\nExample:\n  {}",
            desc.example.replace('\n', "\n  ")
        ));
        text.push_str(&format!("\n\n{TOKEN_SET_NOTE}"));
        (text, 0)
    }
}

/// Every token — regardless of type — accepts an optional `set=` provenance
/// attribute, documented once here rather than duplicated per type.
const TOKEN_SET_NOTE: &str = "Every token type also accepts an optional `set=\"…\"` \
attribute: a free-form provenance id (e.g. a theme/pack id such as \
\"@zenith/theme.cobalt\") stamped by tooling. It is never resolved as a \
reference — only grouped and echoed (see token.set_partially_used in \
`zenith schema diagnostics`).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sentence_keeps_its_period() {
        assert_eq!(first_sentence("One. Two."), "One.");
        assert_eq!(first_sentence("Only one."), "Only one.");
        assert_eq!(
            first_sentence("Opacity (0.0 = clear)."),
            "Opacity (0.0 = clear)."
        );
    }

    #[test]
    fn the_op_list_shows_first_sentences_and_routes_to_op_detail() {
        let (text, code) = ops(false);
        assert_eq!(code, 0);
        let reorder = text
            .lines()
            .find(|l| l.trim_start().starts_with("reorder_pages "))
            .expect("reorder_pages line");
        assert!(reorder.ends_with("given id permutation."), "{reorder}");
        assert!(
            text.ends_with(
                "`zenith schema op <name>` prints the full summary, the fields, and an example."
            ),
            "{text}"
        );
    }

    #[test]
    fn op_fields_fold_side_and_axis_families() {
        let rows = [
            ("node", "node id", true),
            ("padding", "px", false),
            ("padding_x", "px", false),
            ("padding_top", "px", false),
            ("margin", "px >= 0", false),
            ("margin_x", "other", false),
            ("min_w", "px", false),
        ];
        let folded = fold_field_families(&rows);
        let names: Vec<&str> = folded.iter().map(|r| r.0).collect();
        assert_eq!(names, ["node", "padding", "margin", "margin_x", "min_w"]);
        assert_eq!(folded[1].3, ["padding_x", "padding_top"]);
        assert!(folded[2].3.is_empty());
    }

    #[test]
    fn set_layout_detail_lists_each_family_once() {
        let (text, _) = op_detail("set_layout", false);
        assert!(
            text.contains("(also padding_x, padding_y, padding_top"),
            "{text}"
        );
        assert!(!text.contains("\n  padding_left "), "{text}");
        assert!(
            text.contains("(also margin_x, margin_y, margin_top"),
            "{text}"
        );
        assert!(!text.contains("\n  margin_top "), "{text}");
    }
}
