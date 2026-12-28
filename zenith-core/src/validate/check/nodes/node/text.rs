//! Per-kind checks for `text` and `image` nodes.

use std::collections::BTreeSet;

use crate::ast::AssetKind;
use crate::ast::node::{ImageNode, TextNode};
use crate::ast::value::dim_to_px;
use crate::diagnostics::Diagnostic;

use super::kerning::check_kerning_pairs;
use super::shared::{
    AnchorParentCtx, AnchorProps, TokenEnv, check_anchor, check_dimension_geom,
    check_font_features, check_optional_dim, check_spans, check_style_ref, is_valid_blend_mode,
};
use super::suggest::{blend_mode_names, check_unknown_props, push_invalid_value};
use crate::schema::enums::{IMAGE_FITS, TEXT_ALIGNS, TEXT_FORMATS, TEXT_OVERFLOWS, V_ALIGNS};
use crate::suggest::{invalid_value_message, replace_value_fix};
use crate::validate::check::nodes::WalkCtx;
use crate::validate::check::register_id;
use crate::validate::check::visual::{VisualExpect, check_block_styles, check_visual_prop};

pub(in crate::validate::check) fn check_text(
    t: &TextNode,
    ctx: WalkCtx,
    seen_ids: &mut BTreeSet<String>,
    referenced_token_ids: &mut BTreeSet<String>,
    geom_required: bool,
    parent_ctx: AnchorParentCtx,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let WalkCtx {
        resolved_tokens,
        declared_style_ids,
        all_node_ids,
        zone_ids,
        ..
    } = ctx;
    register_id(&t.id, seen_ids, diagnostics);
    if let Some(align) = t.align.as_deref()
        && !TEXT_ALIGNS.contains(&align)
    {
        push_invalid_value(
            &format!("text '{}'", t.id),
            Some(t.id.clone()),
            "align",
            align,
            TEXT_ALIGNS,
            t.source_span,
            diagnostics,
        );
    }
    if let Some(bm) = t.blend_mode.as_deref()
        && !is_valid_blend_mode(bm)
    {
        push_invalid_value(
            &format!("text '{}'", t.id),
            Some(t.id.clone()),
            "blend-mode",
            bm,
            &blend_mode_names(),
            t.source_span,
            diagnostics,
        );
    }
    check_style_ref(
        &t.id,
        t.style.as_deref(),
        declared_style_ids,
        t.source_span,
        diagnostics,
    );

    // A recognized anchor supplies both x and y.
    let anchor_active = check_anchor(
        &t.id,
        AnchorProps {
            anchor: t.anchor.as_deref(),
            anchor_zone: t.anchor_zone.as_deref(),
            anchor_sibling: t.anchor_sibling.as_deref(),
            anchor_parent: t.anchor_parent == Some(true),
            anchor_edge: t.anchor_edge.as_deref(),
            anchor_gap: t.anchor_gap.as_ref(),
        },
        parent_ctx,
        zone_ids,
        t.source_span,
        diagnostics,
    );
    let xy_required = geom_required && !anchor_active;

    // Required geometry.
    {
        let mut tokens = TokenEnv {
            referenced: referenced_token_ids,
            resolved: resolved_tokens,
        };
        check_optional_dim(
            &t.id,
            "x",
            t.x.as_ref(),
            xy_required,
            t.source_span,
            &mut tokens,
            diagnostics,
        );
        check_optional_dim(
            &t.id,
            "y",
            t.y.as_ref(),
            xy_required,
            t.source_span,
            &mut tokens,
            diagnostics,
        );
        check_optional_dim(
            &t.id,
            "w",
            t.w.as_ref(),
            geom_required,
            t.source_span,
            &mut tokens,
            diagnostics,
        );
        check_optional_dim(
            &t.id,
            "h",
            t.h.as_ref(),
            geom_required,
            t.source_span,
            &mut tokens,
            diagnostics,
        );
    }

    // Visual properties.
    check_visual_prop(
        &t.id,
        "fill",
        t.fill.as_ref(),
        VisualExpect::Color,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "stroke",
        t.stroke.as_ref(),
        VisualExpect::Color,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "stroke-width",
        t.stroke_width.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "contrast-bg",
        t.contrast_bg.as_ref(),
        VisualExpect::Color,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "font-family",
        t.font_family.as_ref(),
        VisualExpect::FontFamily,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "font-size",
        t.font_size.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "font-size-min",
        t.font_size_min.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "font-weight",
        t.font_weight.as_ref(),
        VisualExpect::FontWeight,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_font_features(
        &t.id,
        t.font_features.as_deref(),
        t.source_span,
        diagnostics,
    );
    super::shared::check_font_alternates(
        &t.id,
        t.font_alternates.as_deref(),
        t.source_span,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "letter-spacing",
        t.letter_spacing.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_kerning_pairs(
        "text",
        &t.id,
        &t.kerning_pairs,
        t.source_span,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "shadow",
        t.shadow.as_ref(),
        VisualExpect::Shadow,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "filter",
        t.filter.as_ref(),
        VisualExpect::Filter,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &t.id,
        "mask",
        t.mask.as_ref(),
        VisualExpect::Mask,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    if let Some(d) = t.blur.as_ref()
        && d.value < 0.0
    {
        diagnostics.push(Diagnostic::error(
            "node.invalid_geometry",
            format!("text '{}': blur must be >= 0", t.id),
            t.source_span,
            Some(t.id.clone()),
        ));
    }

    // Per-block-role style decls: record every token reference so tokens
    // referenced ONLY via a `block` decl are not falsely flagged unused,
    // and check for missing or wrong-type token refs.
    check_block_styles(
        &t.id,
        &t.block_styles,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );

    // Per-span visual properties. Spans inherit the node id as their
    // subject so token refs in `span ... fill=(token)".." font-weight=..`
    // are registered (otherwise the token is falsely flagged unused) and
    // get the same existence/type/raw-literal validation as node props.
    check_spans(
        &t.id,
        &t.spans,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );

    // Plain text wraps by words, so a newline followed by spaces or a tab
    // loses its indentation. Point at `code`, which keeps it.
    if t.content_format.as_deref() != Some("markdown")
        && t.spans
            .iter()
            .any(|span| span.text.contains("\n ") || span.text.contains("\n\t"))
    {
        diagnostics.push(Diagnostic::warning(
            "text.collapsed_indent",
            format!(
                "text '{}' indents a line after a newline; text collapses whitespace, so the indent is lost. Use a `code` node (`content \"…\"`) for preformatted text",
                t.id
            ),
            t.source_span,
            Some(t.id.clone()),
        ));
    }

    // Validate content format value (an unrecognized value is an Error).
    if let Some(fmt) = t.content_format.as_deref()
        && !TEXT_FORMATS.contains(&fmt)
    {
        diagnostics.push(
            Diagnostic::error(
                "text.invalid_format",
                invalid_value_message(&format!("text '{}'", t.id), "format", fmt, TEXT_FORMATS),
                t.source_span,
                Some(t.id.clone()),
            )
            .with_fix(replace_value_fix("format", fmt, TEXT_FORMATS)),
        );
    }

    // Validate overflow value (an unrecognized value is an Error; the renderer
    // reads it as the default `clip`).
    if let Some(ov) = t.overflow.as_deref()
        && !TEXT_OVERFLOWS.contains(&ov)
    {
        push_invalid_value(
            &format!("text '{}'", t.id),
            Some(t.id.clone()),
            "overflow",
            ov,
            TEXT_OVERFLOWS,
            t.source_span,
            diagnostics,
        );
    }

    // Validate v-align value (an unrecognized value is an Error).
    if let Some(va) = t.v_align.as_deref()
        && !V_ALIGNS.contains(&va)
    {
        diagnostics.push(
            Diagnostic::error(
                "text.invalid_v_align",
                invalid_value_message(&format!("text '{}'", t.id), "v-align", va, V_ALIGNS),
                t.source_span,
                Some(t.id.clone()),
            )
            .with_fix(replace_value_fix("v-align", va, V_ALIGNS)),
        );
    }

    // Text-runaround exclusion: an `text-exclusion` naming an id that
    // does not exist among the document's node ids is advisory (the
    // render proceeds with no exclusion, byte-identical to a node
    // without the attribute). Mirrors `field.unresolved_ref`.
    if let Some(target) = &t.text_exclusion
        && !all_node_ids.contains(target)
    {
        diagnostics.push(Diagnostic::warning(
            "text-exclusion.unresolved_ref",
            format!(
                "text '{}': text-exclusion '{}' matches no node id in the document",
                t.id, target
            ),
            t.source_span,
            Some(t.id.clone()),
        ));
    }

    // Unknown properties.
    check_unknown_props("text", &t.id, &t.unknown_props, t.source_span, diagnostics);
}

pub(in crate::validate::check) fn check_image(
    img: &ImageNode,
    ctx: WalkCtx,
    seen_ids: &mut BTreeSet<String>,
    referenced_token_ids: &mut BTreeSet<String>,
    geom_required: bool,
    parent_ctx: AnchorParentCtx,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let WalkCtx {
        resolved_tokens,
        declared_asset_ids,
        asset_kinds,
        declared_style_ids,
        zone_ids,
        ..
    } = ctx;
    register_id(&img.id, seen_ids, diagnostics);
    if let Some(bm) = img.blend_mode.as_deref()
        && !is_valid_blend_mode(bm)
    {
        push_invalid_value(
            &format!("image '{}'", img.id),
            Some(img.id.clone()),
            "blend-mode",
            bm,
            &blend_mode_names(),
            img.source_span,
            diagnostics,
        );
    }
    check_style_ref(
        &img.id,
        img.style.as_deref(),
        declared_style_ids,
        img.source_span,
        diagnostics,
    );

    // A recognized anchor supplies both x and y.
    let anchor_active = check_anchor(
        &img.id,
        AnchorProps {
            anchor: img.anchor.as_deref(),
            anchor_zone: img.anchor_zone.as_deref(),
            anchor_sibling: img.anchor_sibling.as_deref(),
            anchor_parent: img.anchor_parent == Some(true),
            anchor_edge: img.anchor_edge.as_deref(),
            anchor_gap: img.anchor_gap.as_ref(),
        },
        parent_ctx,
        zone_ids,
        img.source_span,
        diagnostics,
    );
    let xy_required = geom_required && !anchor_active;

    // Required geometry: x, y, w, h must all be present (mirror rect).
    {
        let mut tokens = TokenEnv {
            referenced: referenced_token_ids,
            resolved: resolved_tokens,
        };
        check_optional_dim(
            &img.id,
            "x",
            img.x.as_ref(),
            xy_required,
            img.source_span,
            &mut tokens,
            diagnostics,
        );
        check_optional_dim(
            &img.id,
            "y",
            img.y.as_ref(),
            xy_required,
            img.source_span,
            &mut tokens,
            diagnostics,
        );
        check_optional_dim(
            &img.id,
            "w",
            img.w.as_ref(),
            geom_required,
            img.source_span,
            &mut tokens,
            diagnostics,
        );
        check_optional_dim(
            &img.id,
            "h",
            img.h.as_ref(),
            geom_required,
            img.source_span,
            &mut tokens,
            diagnostics,
        );
    }

    // src-rect: all-four-or-none rule.
    let src_present_count = [
        img.src_x.as_ref(),
        img.src_y.as_ref(),
        img.src_w.as_ref(),
        img.src_h.as_ref(),
    ]
    .iter()
    .filter(|d| d.is_some())
    .count();
    if src_present_count > 0 && src_present_count < 4 {
        diagnostics.push(Diagnostic::error(
            "image.partial_src_rect",
            format!(
                "image '{}': src-x/src-y/src-w/src-h must all be present together; \
                 found {src_present_count} of 4",
                img.id
            ),
            img.source_span,
            Some(img.id.clone()),
        ));
    }

    // src-w/src-h must be > 0 when present (and unit is resolvable to px).
    if let Some(sw) = &img.src_w
        && let Some(sw_px) = dim_to_px(sw.value, &sw.unit)
        && sw_px <= 0.0
    {
        diagnostics.push(Diagnostic::error(
            "image.invalid_src_rect",
            format!("image '{}': src-w must be > 0 (got {})", img.id, sw.value,),
            img.source_span,
            Some(img.id.clone()),
        ));
    }
    if let Some(sh) = &img.src_h
        && let Some(sh_px) = dim_to_px(sh.value, &sh.unit)
        && sh_px <= 0.0
    {
        diagnostics.push(Diagnostic::error(
            "image.invalid_src_rect",
            format!("image '{}': src-h must be > 0 (got {})", img.id, sh.value,),
            img.source_span,
            Some(img.id.clone()),
        ));
    }

    // Unit validation for each src-* field (required=false: partial is already caught above).
    // src-* crop coords are raw dimensions (no token-ref support).
    check_dimension_geom(
        &img.id,
        "src-x",
        img.src_x.as_ref(),
        false,
        img.source_span,
        diagnostics,
    );
    check_dimension_geom(
        &img.id,
        "src-y",
        img.src_y.as_ref(),
        false,
        img.source_span,
        diagnostics,
    );
    check_dimension_geom(
        &img.id,
        "src-w",
        img.src_w.as_ref(),
        false,
        img.source_span,
        diagnostics,
    );
    check_dimension_geom(
        &img.id,
        "src-h",
        img.src_h.as_ref(),
        false,
        img.source_span,
        diagnostics,
    );

    // The referenced asset must exist in the document's assets block.
    if !declared_asset_ids.contains(&img.asset) {
        diagnostics.push(Diagnostic::error(
            "asset.unknown_reference",
            format!(
                "image '{}': references asset '{}' which is not declared in the \
                 assets block",
                img.id, img.asset
            ),
            img.source_span,
            Some(img.id.clone()),
        ));
    }

    // Validate fit (an unrecognized value is an Error).
    if let Some(fit) = &img.fit
        && !IMAGE_FITS.contains(&fit.as_str())
    {
        diagnostics.push(
            Diagnostic::error(
                "image.invalid_fit",
                invalid_value_message(&format!("image '{}'", img.id), "fit", fit, IMAGE_FITS),
                img.source_span,
                Some(img.id.clone()),
            )
            .with_fix(replace_value_fix("fit", fit, IMAGE_FITS)),
        );
    }

    // Visual properties.
    // clip-radius is a dimension token (mirror rect `radius`); only
    // meaningful for clip="rounded" but type-checked whenever present.
    check_visual_prop(
        &img.id,
        "svg-stroke",
        img.svg_stroke.as_ref(),
        VisualExpect::Color,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &img.id,
        "svg-fill",
        img.svg_fill.as_ref(),
        VisualExpect::Color,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &img.id,
        "svg-stroke-width",
        img.svg_stroke_width.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    // SVG-only style properties (svg-stroke/svg-fill/svg-stroke-width) are
    // applied at render time only inside the SVG-asset arm; on a raster asset
    // they are silently ignored. Warn when any is set on an image whose asset is
    // declared with a non-svg kind. Skipped when the asset id is unknown (that
    // has its own `asset.unknown_reference` diagnostic) or when no svg-* prop is
    // set.
    {
        let svg_props: [(&str, bool); 3] = [
            ("svg-stroke", img.svg_stroke.is_some()),
            ("svg-fill", img.svg_fill.is_some()),
            ("svg-stroke-width", img.svg_stroke_width.is_some()),
        ];
        let set_props: Vec<&str> = svg_props
            .iter()
            .filter(|(_, set)| *set)
            .map(|(name, _)| *name)
            .collect();
        if !set_props.is_empty()
            && let Some(kind) = asset_kinds.get(&img.asset)
            && !matches!(kind, AssetKind::Svg)
        {
            let props_list = set_props.join(", ");
            diagnostics.push(Diagnostic::warning(
                "image.svg_style_on_non_svg",
                format!(
                    "image '{}': SVG-only propert{} {} {} ignored because asset '{}' is \
                     of kind '{}', not 'svg'",
                    img.id,
                    if set_props.len() == 1 { "y" } else { "ies" },
                    props_list,
                    if set_props.len() == 1 { "is" } else { "are" },
                    img.asset,
                    kind.kind_str(),
                ),
                img.source_span,
                Some(img.id.clone()),
            ));
        }
    }
    check_visual_prop(
        &img.id,
        "clip-radius",
        img.clip_radius.as_ref(),
        VisualExpect::Dimension,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &img.id,
        "shadow",
        img.shadow.as_ref(),
        VisualExpect::Shadow,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &img.id,
        "filter",
        img.filter.as_ref(),
        VisualExpect::Filter,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    check_visual_prop(
        &img.id,
        "mask",
        img.mask.as_ref(),
        VisualExpect::Mask,
        referenced_token_ids,
        resolved_tokens,
        diagnostics,
    );
    if let Some(d) = img.blur.as_ref()
        && d.value < 0.0
    {
        diagnostics.push(Diagnostic::error(
            "node.invalid_geometry",
            format!("image '{}': blur must be >= 0", img.id),
            img.source_span,
            Some(img.id.clone()),
        ));
    }

    // Unknown properties.
    check_unknown_props(
        "image",
        &img.id,
        &img.unknown_props,
        img.source_span,
        diagnostics,
    );
    // Image is a leaf — no child recursion.
}
