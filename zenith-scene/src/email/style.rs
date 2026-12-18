//! Style, token, and safe inline-CSS resolution for email compilation.

use std::collections::BTreeMap;

use zenith_core::{
    Document, FrameNode, LayoutContainer, LayoutPosition, Node, PropertyValue, ResolvedToken,
    ResolvedValue, Style, TextNode, dim_to_px,
};

use crate::color::parse_color;
use crate::ir::Color;

use super::validate::sanitize_url;

/// Resolved 4-side padding in pixels.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Padding {
    pub(super) top: f64,
    pub(super) right: f64,
    pub(super) bottom: f64,
    pub(super) left: f64,
}

impl Padding {
    pub(super) fn is_zero(self) -> bool {
        self.top <= 0.0 && self.right <= 0.0 && self.bottom <= 0.0 && self.left <= 0.0
    }
}

/// Extracted CTA button metadata when a frame or text node acts as a button.
pub(super) struct CtaSpec<'a> {
    pub(super) url: &'a str,
    pub(super) label: String,
    pub(super) bg_color: String,
    pub(super) vml_bg_color: String,
    pub(super) fg_color: String,
    pub(super) stroke_color: Option<String>,
    pub(super) vml_stroke_color: Option<String>,
    pub(super) font_family: String,
    pub(super) font_size_px: f64,
    pub(super) font_weight: u32,
    pub(super) width_px: f64,
    pub(super) height_px: f64,
    pub(super) radius_px: f64,
    pub(super) align: &'static str,
}

/// Build an ordered `style_id -> &Style` lookup map from `doc.styles`.
pub(super) fn build_style_map(doc: &Document) -> BTreeMap<&str, &Style> {
    doc.styles
        .styles
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect()
}

/// Look up a property in a referenced `Style`.
pub(super) fn style_prop<'a>(
    style_ref: Option<&str>,
    style_map: &'a BTreeMap<&str, &Style>,
    key: &str,
) -> Option<&'a PropertyValue> {
    let sid = style_ref?;
    style_map.get(sid)?.properties.get(key)
}

/// Look up an enum literal in a referenced `Style`.
pub(super) fn style_enum<'a>(
    style_ref: Option<&str>,
    style_map: &'a BTreeMap<&str, &Style>,
    key: &str,
) -> Option<&'a str> {
    match style_prop(style_ref, style_map, key)? {
        PropertyValue::Literal(val) => Some(val.as_str()),
        PropertyValue::TokenRef(_) | PropertyValue::Dimension(_) | PropertyValue::DataRef(_) => {
            None
        }
    }
}

/// Format a non-negative pixel/numeric value deterministically without noisy decimals.
pub(super) fn format_num(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let rounded = value.round();
    if (value - rounded).abs() < 1e-4 {
        format!("{}", rounded as i64)
    } else {
        let s = format!("{value:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Format an [`ir::Color`](Color) as an opaque `#rrggbb` hex string (for Outlook VML).
fn format_opaque_hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

/// Format an [`ir::Color`](Color) into an email-safe CSS color (`#rrggbb` or `rgba(...)`).
fn format_css_color(color: Color, opacity: f64) -> String {
    let eff_alpha = (f64::from(color.a) * opacity.clamp(0.0, 1.0)).round() as u8;
    if eff_alpha == 255 {
        format_opaque_hex(color)
    } else {
        let alpha = f64::from(eff_alpha) / 255.0;
        format!("rgba({},{},{},{alpha:.3})", color.r, color.g, color.b)
    }
}

/// Resolve a color `PropertyValue` (or style fallback) to a parsed [`Color`].
fn resolve_parsed_color(
    prop: Option<&PropertyValue>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    key: &str,
) -> Option<Color> {
    let pv = prop.or_else(|| style_prop(style_ref, style_map, key))?;
    match pv {
        PropertyValue::TokenRef(id) => {
            let hex = resolved.get(id.as_str())?.value.as_color_hex()?;
            parse_color(hex)
        }
        PropertyValue::Literal(raw) => parse_color(raw.trim()),
        PropertyValue::Dimension(_) | PropertyValue::DataRef(_) => None,
    }
}

/// Resolve a color `PropertyValue` (or style fallback) into an email-safe CSS string.
pub(super) fn resolve_color(
    prop: Option<&PropertyValue>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    key: &str,
    opacity: f64,
) -> Option<String> {
    let color = resolve_parsed_color(prop, style_ref, style_map, resolved, key)?;
    Some(format_css_color(color, opacity))
}

/// Resolve a dimension `PropertyValue` (or style fallback) to pixels.
pub(super) fn resolve_dimension_px(
    prop: Option<&PropertyValue>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
    key: &str,
) -> Option<f64> {
    let pv = prop.or_else(|| style_prop(style_ref, style_map, key))?;
    resolve_pv_px(pv, resolved)
}

pub(super) fn resolve_pv_px(
    pv: &PropertyValue,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<f64> {
    match pv {
        PropertyValue::Dimension(dim) => dim_to_px(dim.value, &dim.unit),
        PropertyValue::TokenRef(id) => match &resolved.get(id.as_str())?.value {
            ResolvedValue::Dimension(dim) => dim_to_px(dim.value, &dim.unit),
            ResolvedValue::Number(n) if n.is_finite() => Some(*n),
            ResolvedValue::Number(_)
            | ResolvedValue::Color(_)
            | ResolvedValue::CmykColor { .. }
            | ResolvedValue::FontFamily(_)
            | ResolvedValue::FontWeight(_)
            | ResolvedValue::Gradient(_)
            | ResolvedValue::Shadow(_)
            | ResolvedValue::Filter(_)
            | ResolvedValue::Mask(_)
            | ResolvedValue::Duration(_)
            | ResolvedValue::Easing(_) => None,
        },
        PropertyValue::Literal(raw) => {
            let trimmed = raw.trim();
            let num_str = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
            num_str.parse::<f64>().ok().filter(|v| v.is_finite())
        }
        PropertyValue::DataRef(_) => None,
    }
}

/// Resolve a font-family `PropertyValue` (or style fallback) into a sanitized CSS font stack.
pub(super) fn resolve_font_family(
    prop: Option<&PropertyValue>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<String> {
    let pv = prop.or_else(|| style_prop(style_ref, style_map, "font-family"))?;
    let raw = match pv {
        PropertyValue::TokenRef(id) => match &resolved.get(id.as_str())?.value {
            ResolvedValue::FontFamily(name) => name.as_str(),
            ResolvedValue::Color(_)
            | ResolvedValue::CmykColor { .. }
            | ResolvedValue::Dimension(_)
            | ResolvedValue::Number(_)
            | ResolvedValue::FontWeight(_)
            | ResolvedValue::Gradient(_)
            | ResolvedValue::Shadow(_)
            | ResolvedValue::Filter(_)
            | ResolvedValue::Mask(_)
            | ResolvedValue::Duration(_)
            | ResolvedValue::Easing(_) => return None,
        },
        PropertyValue::Literal(name) => name.as_str(),
        PropertyValue::Dimension(_) | PropertyValue::DataRef(_) => return None,
    };
    Some(safe_font_stack(raw))
}

pub(super) fn safe_font_stack(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return "Arial, Helvetica, sans-serif".to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("mono") || lower.contains("courier") || lower.contains("code") {
        format!("'{trimmed}', 'Courier New', Courier, monospace")
    } else if lower.contains("serif") && !lower.contains("sans") {
        format!("'{trimmed}', Georgia, 'Times New Roman', serif")
    } else {
        format!("'{trimmed}', Arial, Helvetica, sans-serif")
    }
}

/// Resolve a font-weight `PropertyValue` (or style fallback) to numeric weight `100..=900`.
pub(super) fn resolve_font_weight(
    prop: Option<&PropertyValue>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<u32> {
    let pv = prop.or_else(|| style_prop(style_ref, style_map, "font-weight"))?;
    match pv {
        PropertyValue::TokenRef(id) => match &resolved.get(id.as_str())?.value {
            ResolvedValue::FontWeight(w) => Some((*w).clamp(100, 900)),
            ResolvedValue::Number(n) if n.is_finite() => Some((*n as u32).clamp(100, 900)),
            ResolvedValue::Number(_)
            | ResolvedValue::Color(_)
            | ResolvedValue::CmykColor { .. }
            | ResolvedValue::Dimension(_)
            | ResolvedValue::FontFamily(_)
            | ResolvedValue::Gradient(_)
            | ResolvedValue::Shadow(_)
            | ResolvedValue::Filter(_)
            | ResolvedValue::Mask(_)
            | ResolvedValue::Duration(_)
            | ResolvedValue::Easing(_) => None,
        },
        PropertyValue::Literal(raw) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("normal") {
                Some(400)
            } else if trimmed.eq_ignore_ascii_case("medium") {
                Some(500)
            } else if trimmed.eq_ignore_ascii_case("semibold")
                || trimmed.eq_ignore_ascii_case("semi-bold")
            {
                Some(600)
            } else if trimmed.eq_ignore_ascii_case("bold") {
                Some(700)
            } else if trimmed.eq_ignore_ascii_case("light") {
                Some(300)
            } else {
                trimmed.parse::<u32>().ok().map(|w| w.clamp(100, 900))
            }
        }
        PropertyValue::Dimension(_) | PropertyValue::DataRef(_) => None,
    }
}

/// Resolve `line-height` from style into a safe CSS value (`"1.5"` or `"24px"`).
pub(super) fn resolve_line_height_css(
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<String> {
    let pv = style_prop(style_ref, style_map, "line-height")?;
    match pv {
        PropertyValue::Dimension(dim) => {
            dim_to_px(dim.value, &dim.unit).map(|px| format!("{}px", format_num(px)))
        }
        PropertyValue::TokenRef(id) => match &resolved.get(id.as_str())?.value {
            ResolvedValue::Dimension(dim) => {
                dim_to_px(dim.value, &dim.unit).map(|px| format!("{}px", format_num(px)))
            }
            ResolvedValue::Number(n) if n.is_finite() && *n > 0.0 => Some(format_num(*n)),
            ResolvedValue::Number(_)
            | ResolvedValue::Color(_)
            | ResolvedValue::CmykColor { .. }
            | ResolvedValue::FontFamily(_)
            | ResolvedValue::FontWeight(_)
            | ResolvedValue::Gradient(_)
            | ResolvedValue::Shadow(_)
            | ResolvedValue::Filter(_)
            | ResolvedValue::Mask(_)
            | ResolvedValue::Duration(_)
            | ResolvedValue::Easing(_) => None,
        },
        PropertyValue::Literal(raw) => raw
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(format_num),
        PropertyValue::DataRef(_) => None,
    }
}

/// Resolve horizontal alignment (`left`/`center`/`right`/`justify`).
pub(super) fn resolve_h_align(
    explicit: Option<&str>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
) -> Option<&'static str> {
    let raw = explicit.or_else(|| style_enum(style_ref, style_map, "align"))?;
    match raw {
        "start" | "left" => Some("left"),
        "center" => Some("center"),
        "end" | "right" => Some("right"),
        "justify" => Some("justify"),
        _ => None,
    }
}

/// Resolve vertical alignment (`top`/`middle`/`bottom`).
pub(super) fn resolve_v_align(
    explicit: Option<&str>,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
) -> Option<&'static str> {
    let raw = explicit.or_else(|| style_enum(style_ref, style_map, "v-align"))?;
    match raw {
        "top" | "start" => Some("top"),
        "middle" | "center" => Some("middle"),
        "bottom" | "end" => Some("bottom"),
        _ => None,
    }
}

/// Resolve `LayoutContainer` padding (`padding*` overrides `style.padding`).
pub(super) fn resolve_padding(
    container: &LayoutContainer,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Padding {
    let base = container
        .padding
        .as_ref()
        .or_else(|| style_prop(style_ref, style_map, "padding"))
        .and_then(|pv| resolve_pv_px(pv, resolved))
        .unwrap_or(0.0)
        .max(0.0);
    let px_x = container
        .padding_x
        .as_ref()
        .and_then(|pv| resolve_pv_px(pv, resolved))
        .map(|v| v.max(0.0))
        .unwrap_or(base);
    let px_y = container
        .padding_y
        .as_ref()
        .and_then(|pv| resolve_pv_px(pv, resolved))
        .map(|v| v.max(0.0))
        .unwrap_or(base);
    Padding {
        top: container
            .padding_top
            .as_ref()
            .and_then(|pv| resolve_pv_px(pv, resolved))
            .map(|v| v.max(0.0))
            .unwrap_or(px_y),
        right: container
            .padding_right
            .as_ref()
            .and_then(|pv| resolve_pv_px(pv, resolved))
            .map(|v| v.max(0.0))
            .unwrap_or(px_x),
        bottom: container
            .padding_bottom
            .as_ref()
            .and_then(|pv| resolve_pv_px(pv, resolved))
            .map(|v| v.max(0.0))
            .unwrap_or(px_y),
        left: container
            .padding_left
            .as_ref()
            .and_then(|pv| resolve_pv_px(pv, resolved))
            .map(|v| v.max(0.0))
            .unwrap_or(px_x),
    }
}

/// Resolve `LayoutContainer` gap (`container.gap` else `style.gap`, else `0`).
pub(super) fn resolve_gap(
    container: &LayoutContainer,
    style_ref: Option<&str>,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> f64 {
    container
        .gap
        .as_ref()
        .or_else(|| style_prop(style_ref, style_map, "gap"))
        .and_then(|pv| resolve_pv_px(pv, resolved))
        .unwrap_or(0.0)
        .max(0.0)
}

/// Check if a node is visible (`visible != Some(false)`) and not a hidden preheader.
pub(super) fn is_visible_body_node(node: &Node) -> bool {
    match node {
        Node::Rect(n) => n.visible != Some(false),
        Node::Ellipse(n) => n.visible != Some(false),
        Node::Line(n) => n.visible != Some(false),
        Node::Text(n) => n.visible != Some(false) && n.role.as_deref() != Some("preheader"),
        Node::Code(n) => n.visible != Some(false),
        Node::Frame(n) => n.visible != Some(false),
        Node::Group(n) => n.visible != Some(false),
        Node::Image(n) => n.visible != Some(false),
        Node::Polygon(n) => n.visible != Some(false),
        Node::Polyline(n) => n.visible != Some(false),
        Node::Path(n) => n.visible != Some(false),
        Node::Instance(n) => n.visible != Some(false),
        Node::Field(n) => n.visible != Some(false),
        Node::Footnote(_) => true,
        Node::Toc(n) => n.visible != Some(false),
        Node::Shape(n) => n.visible != Some(false),
        Node::Connector(n) => n.visible != Some(false),
        Node::Unknown(_) => true,
        Node::Pattern(n) => n.visible != Some(false),
        Node::Chart(n) => n.visible != Some(false),
        Node::Light(n) => n.visible != Some(false),
        Node::Mesh(n) => n.visible != Some(false),
        Node::Table(n) => n.visible != Some(false),
    }
}

/// Extract `LayoutPosition` from any box node (exhaustive over `Node`).
pub(super) fn node_layout_position(node: &Node) -> Option<&LayoutPosition> {
    match node {
        Node::Rect(n) => n.layout_item.position.as_ref(),
        Node::Ellipse(n) => n.layout_item.position.as_ref(),
        Node::Text(n) => n.layout_item.position.as_ref(),
        Node::Code(n) => n.layout_item.position.as_ref(),
        Node::Frame(n) => n.layout_item.position.as_ref(),
        Node::Group(n) => n.layout_item.position.as_ref(),
        Node::Image(n) => n.layout_item.position.as_ref(),
        Node::Instance(n) => n.layout_item.position.as_ref(),
        Node::Field(n) => n.layout_item.position.as_ref(),
        Node::Toc(n) => n.layout_item.position.as_ref(),
        Node::Table(n) => n.layout_item.position.as_ref(),
        Node::Shape(n) => n.layout_item.position.as_ref(),
        Node::Pattern(n) => n.layout_item.position.as_ref(),
        Node::Chart(n) => n.layout_item.position.as_ref(),
        Node::Mesh(n) => n.layout_item.position.as_ref(),
        Node::Line(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Footnote(_)
        | Node::Connector(_)
        | Node::Unknown(_)
        | Node::Light(_) => None,
    }
}

/// Extract the node's identifier and source span (exhaustive over `Node`).
pub(super) fn node_id_span(node: &Node) -> (&str, Option<zenith_core::Span>) {
    match node {
        Node::Rect(n) => (&n.id, n.source_span),
        Node::Ellipse(n) => (&n.id, n.source_span),
        Node::Line(n) => (&n.id, n.source_span),
        Node::Text(n) => (&n.id, n.source_span),
        Node::Code(n) => (&n.id, n.source_span),
        Node::Frame(n) => (&n.id, n.source_span),
        Node::Group(n) => (&n.id, n.source_span),
        Node::Image(n) => (&n.id, n.source_span),
        Node::Polygon(n) => (&n.id, n.source_span),
        Node::Polyline(n) => (&n.id, n.source_span),
        Node::Path(n) => (&n.id, n.source_span),
        Node::Instance(n) => (&n.id, n.source_span),
        Node::Field(n) => (&n.id, n.source_span),
        Node::Footnote(n) => (&n.id, n.source_span),
        Node::Toc(n) => (&n.id, n.source_span),
        Node::Table(n) => (&n.id, n.source_span),
        Node::Shape(n) => (&n.id, n.source_span),
        Node::Connector(n) => (&n.id, n.source_span),
        Node::Unknown(n) => (n.id.as_deref().unwrap_or(n.kind.as_str()), n.source_span),
        Node::Pattern(n) => (&n.id, n.source_span),
        Node::Chart(n) => (&n.id, n.source_span),
        Node::Light(n) => (&n.id, n.source_span),
        Node::Mesh(n) => (&n.id, n.source_span),
    }
}

/// Extract explicit pixel width on a node when declared (used for row `<td>` widths).
pub(super) fn node_declared_width_px(
    node: &Node,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<f64> {
    let pv = match node {
        Node::Rect(n) => n.w.as_ref(),
        Node::Ellipse(n) => n.w.as_ref(),
        Node::Text(n) => n.w.as_ref(),
        Node::Code(n) => n.w.as_ref(),
        Node::Frame(n) => n.w.as_ref(),
        Node::Group(n) => n.w.as_ref(),
        Node::Image(n) => n.w.as_ref(),
        Node::Field(n) => n.w.as_ref(),
        Node::Toc(n) => n.w.as_ref(),
        Node::Table(n) => n.w.as_ref(),
        Node::Shape(n) => n.w.as_ref(),
        Node::Pattern(n) => n.w.as_ref(),
        Node::Chart(n) => n.w.as_ref(),
        Node::Mesh(n) => n.w.as_ref(),
        Node::Line(_)
        | Node::Polygon(_)
        | Node::Polyline(_)
        | Node::Path(_)
        | Node::Instance(_)
        | Node::Footnote(_)
        | Node::Connector(_)
        | Node::Unknown(_)
        | Node::Light(_) => None,
    }?;
    resolve_pv_px(pv, resolved).filter(|w| *w > 0.0)
}

/// Detect whether a [`FrameNode`] should compile as an Outlook VML + HTML CTA button.
///
/// Matches either:
/// - `frame.role` is `"cta"` or `"button"`, OR
/// - a filled & rounded frame containing a single visible linked [`TextNode`].
///
/// Returns `None` if no valid sanitized link exists (falling back to normal frame
/// rendering so unsafe links are stripped with `email.unsafe_url`).
pub(super) fn detect_frame_cta<'a>(
    frame: &'a FrameNode,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<CtaSpec<'a>> {
    let role_is_cta = matches!(frame.role.as_deref(), Some("cta" | "button"));
    let frame_style = frame.style.as_deref();
    let frame_opacity = frame.opacity.unwrap_or(1.0);

    let bg_parsed = resolve_parsed_color(
        frame.fill.as_ref(),
        frame_style,
        style_map,
        resolved,
        "fill",
    );
    let bg_resolved = bg_parsed.map(|c| format_css_color(c, frame_opacity));
    let vml_bg_color = bg_parsed
        .map(format_opaque_hex)
        .unwrap_or_else(|| "#2563eb".to_owned());
    let radius_resolved = resolve_dimension_px(
        frame.radius.as_ref(),
        frame_style,
        style_map,
        resolved,
        "radius",
    );

    if !role_is_cta && !(bg_resolved.is_some() && radius_resolved.is_some_and(|r| r > 0.0)) {
        return None;
    }

    let mut visible_children = frame.children.iter().filter(|n| is_visible_body_node(n));
    let first_child = visible_children.next()?;
    if visible_children.next().is_some() {
        return None;
    }
    let Node::Text(text) = first_child else {
        return None;
    };

    let raw_url = text.spans.iter().find_map(|s| s.link.as_deref())?;
    let safe_url = sanitize_url(raw_url)?;
    let label: String = text.spans.iter().map(|s| s.text.as_str()).collect();
    if label.trim().is_empty() {
        return None;
    }

    let text_style = text.style.as_deref();
    let text_opacity = frame_opacity * text.opacity.unwrap_or(1.0);
    let span_fill = text.spans.iter().find_map(|s| s.fill.as_ref());
    let fg_color = resolve_color(
        text.fill.as_ref().or(span_fill),
        text_style,
        style_map,
        resolved,
        "fill",
        text_opacity,
    )
    .unwrap_or_else(|| "#ffffff".to_owned());

    let stroke_parsed = resolve_parsed_color(
        frame.stroke.as_ref(),
        frame_style,
        style_map,
        resolved,
        "stroke",
    );
    let stroke_color = stroke_parsed.map(|c| format_css_color(c, frame_opacity));
    let vml_stroke_color = stroke_parsed.map(format_opaque_hex);
    let font_family =
        resolve_font_family(text.font_family.as_ref(), text_style, style_map, resolved)
            .unwrap_or_else(|| "Arial, Helvetica, sans-serif".to_owned());
    let font_size_px = resolve_dimension_px(
        text.font_size.as_ref(),
        text_style,
        style_map,
        resolved,
        "font-size",
    )
    .unwrap_or(16.0);
    let font_weight =
        resolve_font_weight(text.font_weight.as_ref(), text_style, style_map, resolved)
            .unwrap_or(700);
    let width_px = resolve_dimension_px(frame.w.as_ref(), frame_style, style_map, resolved, "w")
        .unwrap_or(200.0)
        .max(40.0);
    let height_px = resolve_dimension_px(frame.h.as_ref(), frame_style, style_map, resolved, "h")
        .unwrap_or(44.0)
        .max(20.0);
    let radius_px = radius_resolved.unwrap_or(6.0).max(0.0);
    let align = clamp_cta_align(
        resolve_h_align(text.align.as_deref(), text_style, style_map).or(
            match frame.container.align.as_ref() {
                Some(zenith_core::LayoutAlign::Center) => Some("center"),
                Some(zenith_core::LayoutAlign::End) => Some("right"),
                Some(zenith_core::LayoutAlign::Start) => Some("left"),
                Some(zenith_core::LayoutAlign::Stretch | zenith_core::LayoutAlign::Unknown(_))
                | None => None,
            },
        ),
    );

    Some(CtaSpec {
        url: safe_url,
        label,
        bg_color: bg_resolved.unwrap_or_else(|| "#2563eb".to_owned()),
        vml_bg_color,
        fg_color,
        stroke_color,
        vml_stroke_color,
        font_family,
        font_size_px,
        font_weight,
        width_px,
        height_px,
        radius_px,
        align,
    })
}

/// Detect whether a standalone [`TextNode`] acts as a CTA button.
pub(super) fn detect_text_cta<'a>(
    text: &'a TextNode,
    style_map: &BTreeMap<&str, &Style>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> Option<CtaSpec<'a>> {
    if !matches!(text.role.as_deref(), Some("cta" | "button")) {
        return None;
    }
    let raw_url = text.spans.iter().find_map(|s| s.link.as_deref())?;
    let safe_url = sanitize_url(raw_url)?;
    let label: String = text.spans.iter().map(|s| s.text.as_str()).collect();
    if label.trim().is_empty() {
        return None;
    }
    let text_style = text.style.as_deref();
    let opacity = text.opacity.unwrap_or(1.0);
    let span_fill = text.spans.iter().find_map(|s| s.fill.as_ref());
    let fg_color = resolve_color(
        text.fill.as_ref().or(span_fill),
        text_style,
        style_map,
        resolved,
        "fill",
        opacity,
    )
    .unwrap_or_else(|| "#ffffff".to_owned());
    let bg_parsed = style_prop(text_style, style_map, "highlight")
        .and_then(|pv| resolve_parsed_color(Some(pv), None, style_map, resolved, "highlight"));
    let bg_color = bg_parsed
        .map(|c| format_css_color(c, opacity))
        .unwrap_or_else(|| "#2563eb".to_owned());
    let vml_bg_color = bg_parsed
        .map(format_opaque_hex)
        .unwrap_or_else(|| "#2563eb".to_owned());
    let font_family =
        resolve_font_family(text.font_family.as_ref(), text_style, style_map, resolved)
            .unwrap_or_else(|| "Arial, Helvetica, sans-serif".to_owned());
    let font_size_px = resolve_dimension_px(
        text.font_size.as_ref(),
        text_style,
        style_map,
        resolved,
        "font-size",
    )
    .unwrap_or(16.0);
    let font_weight =
        resolve_font_weight(text.font_weight.as_ref(), text_style, style_map, resolved)
            .unwrap_or(700);
    let width_px = resolve_dimension_px(text.w.as_ref(), text_style, style_map, resolved, "w")
        .unwrap_or(200.0)
        .max(40.0);
    let height_px = resolve_dimension_px(text.h.as_ref(), text_style, style_map, resolved, "h")
        .unwrap_or(44.0)
        .max(20.0);
    let radius_px = resolve_dimension_px(None, text_style, style_map, resolved, "radius")
        .unwrap_or(6.0)
        .max(0.0);
    let align = clamp_cta_align(resolve_h_align(
        text.align.as_deref(),
        text_style,
        style_map,
    ));

    Some(CtaSpec {
        url: safe_url,
        label,
        bg_color,
        vml_bg_color,
        fg_color,
        stroke_color: None,
        vml_stroke_color: None,
        font_family,
        font_size_px,
        font_weight,
        width_px,
        height_px,
        radius_px,
        align,
    })
}

fn clamp_cta_align(align: Option<&'static str>) -> &'static str {
    match align {
        Some(a @ ("left" | "center" | "right")) => a,
        Some(_) | None => "center",
    }
}
