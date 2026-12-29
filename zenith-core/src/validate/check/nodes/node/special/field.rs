//! Per-kind check for the `field` node.

use std::collections::BTreeSet;

use crate::ast::node::FieldNode;
use crate::diagnostics::Diagnostic;
use crate::schema::enums::TEXT_ALIGNS;
use crate::suggest::{invalid_value_message, replace_value_fix};

use crate::validate::check::nodes::WalkCtx;
use crate::validate::check::nodes::node::shared::{
    AnchorParentCtx, AnchorProps, check_anchor, check_style_ref,
};
use crate::validate::check::nodes::node::suggest::{check_unknown_props, push_invalid_value};
use crate::validate::check::register_id;
use crate::validate::check::visual::{VisualExpect, check_visual_prop};

// ── field validation ──────────────────────────────────────────────────────────

/// The known v0 field types.
const KNOWN_FIELD_TYPES: &[&str] = &[
    "running-head",
    "page-number",
    "page-ref",
    "page-count",
    "section-page-number",
    "section-page-count",
    "section-name",
    "aggregate",
];

/// Validate a `field` node:
/// - its own `id` participates in GLOBAL uniqueness;
/// - `type` must be one of the known field types → else `field.unknown_type`
///   (Warning);
/// - a `page-ref` field whose `target` matches no node id anywhere in the
///   document → `field.unresolved_ref` (Warning);
/// - `style`/`fill`/`font-family`/`font-size` are validated like a text node's,
///   and any token refs are registered so they are not flagged unused.
///
/// A field is a leaf — it does not recurse. Geometry is optional (an absent
/// x/w defaults to the page live area at compile time), so no missing-geometry
/// error is raised here.
pub(in crate::validate::check) fn check_field(
    field: &FieldNode,
    ctx: WalkCtx,
    seen_ids: &mut BTreeSet<String>,
    referenced_token_ids: &mut BTreeSet<String>,
    parent_ctx: AnchorParentCtx,
    group_row_table: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let WalkCtx {
        resolved_tokens,
        declared_style_ids,
        all_node_ids,
        zone_ids,
        ..
    } = ctx;
    register_id(&field.id, seen_ids, diagnostics);
    check_style_ref(
        &field.id,
        field.style.as_deref(),
        declared_style_ids,
        field.source_span,
        diagnostics,
    );

    // Validate the anchor value (geometry is all-optional for fields anyway).
    check_anchor(
        &field.id,
        AnchorProps {
            anchor: field.anchor.as_deref(),
            anchor_zone: field.anchor_zone.as_deref(),
            anchor_sibling: field.anchor_sibling.as_deref(),
            anchor_parent: field.anchor_parent == Some(true),
            anchor_edge: field.anchor_edge.as_deref(),
            anchor_gap: field.anchor_gap.as_ref(),
        },
        parent_ctx,
        zone_ids,
        field.source_span,
        diagnostics,
    );

    // Unknown field type → Error.
    if !KNOWN_FIELD_TYPES.contains(&field.field_type.as_str()) {
        diagnostics.push(
            Diagnostic::error(
                "field.unknown_type",
                invalid_value_message(
                    &format!("field '{}'", field.id),
                    "type",
                    &field.field_type,
                    KNOWN_FIELD_TYPES,
                ),
                field.source_span,
                Some(field.id.clone()),
            )
            .with_fix(replace_value_fix(
                "type",
                &field.field_type,
                KNOWN_FIELD_TYPES,
            )),
        );
    }

    // A page-ref field with an unresolvable target → Warning. A page-ref with no
    // target at all is also unresolved (nothing to point at).
    if field.field_type == "aggregate" {
        match field.target.as_deref() {
            None => diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!(
                    "field '{}': type=\"aggregate\" requires target=\"<table>.<aggregate>\"",
                    field.id
                ),
                field.source_span,
                Some(field.id.clone()),
            )),
            Some(t) => match t.split_once('.') {
                Some((tbl, agg)) if !tbl.is_empty() && !agg.is_empty() => {
                    if !all_node_ids.contains(tbl) {
                        diagnostics.push(Diagnostic::error(
                            "table.sum_invalid_value",
                            format!("field '{}': target table '{tbl}' does not exist", field.id),
                            field.source_span,
                            Some(field.id.clone()),
                        ));
                    }
                }
                _ => diagnostics.push(Diagnostic::error(
                    "table.sum_invalid_value",
                    format!(
                        "field '{}': target {t:?} must have the form \"<table>.<aggregate>\"",
                        field.id
                    ),
                    field.source_span,
                    Some(field.id.clone()),
                )),
            },
        }
        match field.scope.as_deref() {
            Some("page" | "running" | "brought-forward") => {}
            Some("group") => {
                let target_table = field
                    .target
                    .as_deref()
                    .and_then(|t| t.split_once('.'))
                    .map(|(tbl, _)| tbl);
                let valid = target_table.is_some() && group_row_table == target_table;
                if !valid {
                    diagnostics.push(Diagnostic::error(
                        "table.sum_invalid_value",
                        format!(
                            "field '{}': scope \"group\" is only valid inside a group-header or group-footer row of the target table",
                            field.id
                        ),
                        field.source_span,
                        Some(field.id.clone()),
                    ));
                }
            }
            Some(other) => diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!(
                    "field '{}': unknown scope {other:?} (allowed: page, running, brought-forward, group)",
                    field.id
                ),
                field.source_span,
                Some(field.id.clone()),
            )),
            None => diagnostics.push(Diagnostic::error(
                "table.sum_invalid_value",
                format!(
                    "field '{}': type=\"aggregate\" requires scope (page, running, brought-forward, or group)",
                    field.id
                ),
                field.source_span,
                Some(field.id.clone()),
            )),
        }
    }

    if field.field_type == "page-ref" {
        let resolved = field
            .target
            .as_ref()
            .map(|t| all_node_ids.contains(t))
            .unwrap_or(false);
        if !resolved {
            diagnostics.push(Diagnostic::warning(
                "field.unresolved_ref",
                format!(
                    "field '{}': page-ref target {} matches no node id in the document",
                    field.id,
                    field
                        .target
                        .as_deref()
                        .map(|t| format!("'{t}'"))
                        .unwrap_or_else(|| "(absent)".to_owned())
                ),
                field.source_span,
                Some(field.id.clone()),
            ));
        }
    }

    // Visual properties (mirror the text-node checks).
    check_visual_prop(
        &field.id,
        "fill",
        field.fill.as_ref(),
        VisualExpect::Color,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &field.id,
        "font-family",
        field.font_family.as_ref(),
        VisualExpect::FontFamily,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &field.id,
        "font-size",
        field.font_size.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );

    // Unknown properties on the field node.
    check_unknown_props(
        "field",
        &field.id,
        &field.unknown_props,
        field.source_span,
        diagnostics,
    );

    if let Some(align) = field.align.as_deref()
        && !TEXT_ALIGNS.contains(&align)
    {
        push_invalid_value(
            &format!("field '{}'", field.id),
            Some(field.id.clone()),
            "align",
            align,
            TEXT_ALIGNS,
            field.source_span,
            diagnostics,
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::{KdlAdapter, KdlSource, validate};

    #[test]
    fn field_align_validates_against_text_aligns() {
        let valid = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" title="D" {
    page id="p1" w=(px)400 h=(px)300 {
      field id="f1" type="page-number" format="Page {page} of {pages}" align="end" x=(px)20 y=(px)20 w=(px)100 h=(px)20
    }
  }
}"##;
        let doc_ok = KdlAdapter.parse(valid.as_bytes()).expect("parse valid");
        assert!(
            validate(&doc_ok).diagnostics.is_empty(),
            "valid field format and align must produce zero diagnostics"
        );

        let invalid = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" title="D" {
    page id="p1" w=(px)400 h=(px)300 {
      field id="f1" type="page-number" align="diagonal" x=(px)20 y=(px)20 w=(px)100 h=(px)20
    }
  }
}"##;
        let doc_bad = KdlAdapter.parse(invalid.as_bytes()).expect("parse invalid");
        let rep = validate(&doc_bad);
        assert!(
            rep.diagnostics
                .iter()
                .any(|d| d.code == "node.invalid_value" && d.subject_id.as_deref() == Some("f1")),
            "expected node.invalid_value on invalid field align, got {:?}",
            rep.diagnostics
        );
    }
}
