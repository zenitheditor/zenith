//! Table-based responsive HTML email compiler.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use zenith_core::{
    Diagnostic, Document, FrameNode, GroupNode, ImageNode, LayoutAlign, LayoutKind, LayoutPosition,
    LineNode, Node, Page, PropertyValue, RectNode, ResolvedToken, Span, Style, TextNode, dim_to_px,
};

use super::style::{
    CtaSpec, build_style_map, detect_frame_cta, detect_text_cta, format_num, is_visible_body_node,
    node_declared_width_px, node_id_span, node_layout_position, resolve_color,
    resolve_dimension_px, resolve_font_family, resolve_font_weight, resolve_gap, resolve_h_align,
    resolve_line_height_css, resolve_padding,
};
use super::table::render_table;
use super::text::compile_email_text;
use super::types::{EmailAttachment, EmailCompileOptions, EmailOutput, PreloadedEmailAsset};
use super::validate::{
    assign_unique_cid, check_gmail_clip, escape_html, sanitize_image_url, sanitize_url,
};

pub(super) struct CompileCtx<'a> {
    doc: &'a Document,
    pub(super) style_map: &'a BTreeMap<&'a str, &'a Style>,
    resolved: &'a BTreeMap<String, ResolvedToken>,
    assets: &'a BTreeMap<String, PreloadedEmailAsset>,
    opts: EmailCompileOptions,
    attachments: Vec<EmailAttachment>,
    attached_cids: BTreeSet<String>,
    asset_cids: BTreeMap<String, String>,
    diagnostics: Vec<Diagnostic>,
}

impl CompileCtx<'_> {
    pub(super) fn color(
        &self,
        prop: Option<&PropertyValue>,
        style_ref: Option<&str>,
        key: &str,
        opacity: f64,
    ) -> Option<String> {
        resolve_color(prop, style_ref, self.style_map, self.resolved, key, opacity)
    }

    pub(super) fn dim(
        &self,
        prop: Option<&PropertyValue>,
        style_ref: Option<&str>,
        key: &str,
    ) -> Option<f64> {
        resolve_dimension_px(prop, style_ref, self.style_map, self.resolved, key)
    }
}

/// Compile a single page of a prepared [`Document`] into responsive,
/// table-based HTML email, a deterministic plain-text companion, CID
/// attachments, and email-specific diagnostics.
#[must_use]
pub fn compile_email_page(
    doc: &Document,
    resolved: &BTreeMap<String, ResolvedToken>,
    assets: &BTreeMap<String, PreloadedEmailAsset>,
    opts: EmailCompileOptions,
) -> EmailOutput {
    compile_email_page_with_lang(doc, resolved, assets, opts, None, None)
}

/// Like [`compile_email_page`], with optional validated BCP 47 `lang` and
/// explicit [`TextDirection`](zenith_core::TextDirection). When both are `None`,
/// output is byte-identical to [`compile_email_page`].
#[must_use]
pub fn compile_email_page_with_lang(
    doc: &Document,
    resolved: &BTreeMap<String, ResolvedToken>,
    assets: &BTreeMap<String, PreloadedEmailAsset>,
    opts: EmailCompileOptions,
    lang: Option<&str>,
    direction: Option<zenith_core::TextDirection>,
) -> EmailOutput {
    if doc.body.pages.is_empty() {
        return EmailOutput {
            html: String::new(),
            text: String::new(),
            attachments: Vec::new(),
            diagnostics: vec![Diagnostic::advisory(
                "scene.no_pages",
                "document contains no pages for email compilation",
                None,
                None,
            )],
        };
    }
    let Some(page) = doc.body.pages.get(opts.page_index) else {
        return EmailOutput {
            html: String::new(),
            text: String::new(),
            attachments: Vec::new(),
            diagnostics: vec![Diagnostic::advisory(
                "scene.page_out_of_range",
                format!(
                    "email page index {} is out of range ({} page(s))",
                    opts.page_index,
                    doc.body.pages.len()
                ),
                None,
                None,
            )],
        };
    };

    let style_map = build_style_map(doc);
    let mut cx = CompileCtx {
        doc,
        style_map: &style_map,
        resolved,
        assets,
        opts,
        attachments: Vec::new(),
        attached_cids: BTreeSet::new(),
        asset_cids: BTreeMap::new(),
        diagnostics: Vec::new(),
    };

    let html = render_page_html(&mut cx, page, lang, direction);
    check_gmail_clip(html.len(), &page.id, page.source_span, &mut cx.diagnostics);
    let text = compile_email_text(doc, page, resolved);

    EmailOutput {
        html,
        text,
        attachments: cx.attachments,
        diagnostics: cx.diagnostics,
    }
}

fn render_page_html(
    cx: &mut CompileCtx<'_>,
    page: &Page,
    lang: Option<&str>,
    direction: Option<zenith_core::TextDirection>,
) -> String {
    let title = cx
        .doc
        .project
        .as_ref()
        .map(|p| p.name.trim())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            cx.doc
                .body
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            page.name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("Email");

    let page_bg = resolve_color(
        page.background.as_ref(),
        None,
        cx.style_map,
        cx.resolved,
        "fill",
        1.0,
    )
    .unwrap_or_else(|| "#ffffff".to_owned());

    let page_w = dim_to_px(page.width.value, &page.width.unit).unwrap_or(600.0);
    let max_w = if cx.opts.max_width_px > 0.0 && page_w > 0.0 {
        page_w.min(cx.opts.max_width_px)
    } else if cx.opts.max_width_px > 0.0 {
        cx.opts.max_width_px
    } else {
        600.0
    };
    let max_w_str = format_num(max_w.max(1.0));

    let preheader = collect_preheader_text(&page.children);

    let mut body_rows = String::new();
    for child in &page.children {
        if !is_visible_body_node(child) {
            continue;
        }
        if matches!(node_layout_position(child), Some(LayoutPosition::Absolute)) {
            emit_absolute_overlap(child, &mut cx.diagnostics);
        }
        let child_html = render_node(cx, child, None, 1.0);
        if !child_html.is_empty() {
            let _ = write!(
                body_rows,
                "<tr><td style=\"padding:0;margin:0;\">{child_html}</td></tr>"
            );
        }
    }

    let mut out = String::with_capacity(2048 + body_rows.len());
    let has_lang_or_dir = lang.is_some() || direction.is_some();
    let html_lang = lang.unwrap_or("en");
    let dir_attr = if has_lang_or_dir {
        Some(zenith_core::resolve_direction(
            direction.unwrap_or(zenith_core::TextDirection::Auto),
            lang,
        ))
    } else {
        None
    };

    out.push_str("<!DOCTYPE html>\n");
    if let Some(dir) = dir_attr {
        let _ = writeln!(
            out,
            "<html lang=\"{}\" dir=\"{dir}\" xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\">",
            escape_html(html_lang)
        );
    } else {
        out.push_str("<html lang=\"en\" xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\">\n");
    }
    out.push_str("<head>\n");
    out.push_str("<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<meta http-equiv=\"X-UA-Compatible\" content=\"IE=edge\">\n");
    out.push_str("<meta name=\"x-apple-disable-message-reformatting\">\n");
    out.push_str("<meta name=\"color-scheme\" content=\"light dark\">\n");
    out.push_str("<meta name=\"supported-color-schemes\" content=\"light dark\">\n");
    let _ = writeln!(out, "<title>{}</title>", escape_html(title));
    out.push_str("<!--[if mso]><noscript><xml><o:OfficeDocumentSettings><o:PixelsPerInch>96</o:PixelsPerInch></o:OfficeDocumentSettings></xml></noscript><![endif]-->\n");
    out.push_str("<style>:root{color-scheme:light dark;supported-color-schemes:light dark;}body,table,td,p,a{-webkit-text-size-adjust:100%;-ms-text-size-adjust:100%;}table,td{mso-table-lspace:0pt;mso-table-rspace:0pt;}img{-ms-interpolation-mode:bicubic;border:0;height:auto;line-height:100%;outline:none;text-decoration:none;}</style>\n");
    out.push_str("</head>\n");
    if let Some(dir) = dir_attr {
        let _ = writeln!(
            out,
            "<body dir=\"{dir}\" style=\"margin:0;padding:0;background-color:{page_bg};width:100%;\">"
        );
    } else {
        let _ = writeln!(
            out,
            "<body style=\"margin:0;padding:0;background-color:{page_bg};width:100%;\">"
        );
    }

    if !preheader.is_empty() {
        let _ = writeln!(
            out,
            "<div style=\"display:none;font-size:1px;color:#ffffff;line-height:1px;max-height:0px;max-width:0px;opacity:0;overflow:hidden;mso-hide:all;\">{}</div>",
            escape_html(&preheader)
        );
    }

    let _ = write!(
        out,
        "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;background-color:{page_bg};\"><tr><td align=\"center\" style=\"padding:0;margin:0;\">"
    );
    let _ = write!(
        out,
        "<!--[if mso]><table role=\"presentation\" align=\"center\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"{max_w_str}\" style=\"width:{max_w_str}px;\"><tr><td><![endif]-->"
    );
    let _ = write!(
        out,
        "<table role=\"presentation\" align=\"center\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"max-width:{max_w_str}px;width:100%;margin:0 auto;\">{body_rows}</table>"
    );
    out.push_str("<!--[if mso]></td></tr></table><![endif]-->");
    out.push_str("</td></tr></table>\n</body>\n</html>\n");
    out
}

fn collect_preheader_text(nodes: &[Node]) -> String {
    let mut parts: Vec<String> = Vec::new();
    collect_preheader_walk(nodes, &mut parts);
    parts.join(" ")
}

fn collect_preheader_walk(nodes: &[Node], parts: &mut Vec<String>) {
    for node in nodes {
        match node {
            Node::Text(t) => {
                if t.visible != Some(false) && t.role.as_deref() == Some("preheader") {
                    let text: String = t.spans.iter().map(|s| s.text.as_str()).collect();
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed.to_owned());
                    }
                }
            }
            Node::Frame(f) => {
                if f.visible != Some(false) {
                    collect_preheader_walk(&f.children, parts);
                }
            }
            Node::Group(g) => {
                if g.visible != Some(false) {
                    collect_preheader_walk(&g.children, parts);
                }
            }
            Node::Table(tbl) => {
                if tbl.visible != Some(false) {
                    for row in &tbl.rows {
                        for cell in &row.cells {
                            collect_preheader_walk(&cell.children, parts);
                        }
                    }
                }
            }
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Path(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Footnote(_)
            | Node::Toc(_)
            | Node::Shape(_)
            | Node::Connector(_)
            | Node::Unknown(_)
            | Node::Pattern(_)
            | Node::Chart(_)
            | Node::Light(_)
            | Node::Mesh(_) => {}
        }
    }
}

pub(super) fn render_node(
    cx: &mut CompileCtx<'_>,
    node: &Node,
    inherited_style: Option<&str>,
    parent_opacity: f64,
) -> String {
    if !is_visible_body_node(node) {
        return String::new();
    }
    let unsupported: Option<(&str, &str, Option<Span>)> = match node {
        Node::Frame(frame) => return render_frame(cx, frame, parent_opacity),
        Node::Group(group) => return render_group(cx, group, inherited_style, parent_opacity),
        Node::Text(text) => return render_text(cx, text, inherited_style, parent_opacity),
        Node::Table(table) => return render_table(cx, table, parent_opacity),
        Node::Image(img) => return render_image(cx, img),
        Node::Line(line) => return render_line(cx, line, parent_opacity),
        Node::Rect(rect) => return render_rect(cx, rect, parent_opacity),
        Node::Ellipse(n) => Some((&n.id, "ellipse", n.source_span)),
        Node::Code(n) => Some((&n.id, "code", n.source_span)),
        Node::Polygon(n) => Some((&n.id, "polygon", n.source_span)),
        Node::Polyline(n) => Some((&n.id, "polyline", n.source_span)),
        Node::Path(n) => Some((&n.id, "path", n.source_span)),
        Node::Instance(n) => Some((&n.id, "instance", n.source_span)),
        Node::Field(n) => Some((&n.id, "field", n.source_span)),
        Node::Footnote(n) => Some((&n.id, "footnote", n.source_span)),
        Node::Toc(n) => Some((&n.id, "toc", n.source_span)),
        Node::Shape(n) => Some((&n.id, "shape", n.source_span)),
        Node::Connector(n) => Some((&n.id, "connector", n.source_span)),
        Node::Unknown(n) => Some((
            n.id.as_deref().unwrap_or(n.kind.as_str()),
            &n.kind,
            n.source_span,
        )),
        Node::Pattern(n) => Some((&n.id, "pattern", n.source_span)),
        Node::Chart(n) => Some((&n.id, "chart", n.source_span)),
        Node::Light(n) => Some((&n.id, "light", n.source_span)),
        Node::Mesh(n) => Some((&n.id, "mesh", n.source_span)),
    };
    if let Some((id, kind, span)) = unsupported {
        cx.diagnostics.push(Diagnostic::warning(
            "email.unsupported_node",
            format!(
                "node '{id}' of kind '{kind}' is not supported in email export and was skipped"
            ),
            span,
            Some(id.to_owned()),
        ));
    }
    String::new()
}

fn emit_absolute_overlap(node: &Node, diagnostics: &mut Vec<Diagnostic>) {
    let (id, span) = node_id_span(node);
    diagnostics.push(Diagnostic::warning(
        "email.absolute_overlap",
        format!(
            "node '{id}' uses absolute positioning, which is unsupported in email layout; falling back to source order"
        ),
        span,
        Some(id.to_owned()),
    ));
}

fn render_cta_html(cta: &CtaSpec<'_>) -> String {
    let url = escape_html(cta.url);
    let label = escape_html(&cta.label);
    let w = format_num(cta.width_px);
    let h = format_num(cta.height_px);
    let r = format_num(cta.radius_px);
    let fs = format_num(cta.font_size_px);
    let arc = ((cta.radius_px / cta.height_px.max(1.0)) * 100.0)
        .round()
        .clamp(0.0, 50.0);
    let arc_str = format_num(arc);
    let vml_stroke = cta.vml_stroke_color.as_deref().unwrap_or(&cta.vml_bg_color);
    let border_css = cta
        .stroke_color
        .as_deref()
        .map(|s| format!("border:1px solid {s};"))
        .unwrap_or_default();

    format!(
        "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\"><tr><td align=\"{align}\" style=\"padding:4px 0;\">\
        <!--[if mso]><v:roundrect xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:w=\"urn:schemas-microsoft-com:office:word\" href=\"{url}\" style=\"height:{h}px;v-text-anchor:middle;width:{w}px;\" arcsize=\"{arc_str}%\" strokecolor=\"{vml_stroke}\" fillcolor=\"{vml_bg}\"><w:anchorlock/><center style=\"color:{fg};font-family:{font};font-size:{fs}px;font-weight:{fw};\">{label}</center></v:roundrect><![endif]-->\
        <!--[if !mso]><!--><a href=\"{url}\" style=\"display:inline-block;background-color:{bg};color:{fg};font-family:{font};font-size:{fs}px;font-weight:{fw};line-height:{h}px;text-align:center;text-decoration:none;border-radius:{r}px;padding:0 20px;{border_css}mso-hide:all;\">{label}</a><!--<![endif]-->\
        </td></tr></table>",
        align = cta.align,
        vml_bg = cta.vml_bg_color,
        bg = cta.bg_color,
        fg = cta.fg_color,
        font = cta.font_family,
        fw = cta.font_weight,
    )
}

fn render_frame(cx: &mut CompileCtx<'_>, frame: &FrameNode, parent_opacity: f64) -> String {
    if let Some(cta) = detect_frame_cta(frame, cx.style_map, cx.resolved) {
        return render_cta_html(&cta);
    }

    match &frame.layout {
        Some(LayoutKind::Absolute) => {
            cx.diagnostics.push(Diagnostic::warning(
                "email.absolute_overlap",
                format!(
                    "frame '{}' uses absolute layout, which may overlap in email clients; falling back to source order",
                    frame.id
                ),
                frame.source_span,
                Some(frame.id.clone()),
            ));
        }
        Some(LayoutKind::Grid) => {
            cx.diagnostics.push(Diagnostic::warning(
                "email.absolute_overlap",
                format!(
                    "frame '{}' uses grid layout, which falls back to stacked source order in email clients",
                    frame.id
                ),
                frame.source_span,
                Some(frame.id.clone()),
            ));
        }
        Some(LayoutKind::Unknown(kind)) => {
            cx.diagnostics.push(Diagnostic::warning(
                "email.absolute_overlap",
                format!(
                    "frame '{}' uses unrecognized layout '{kind}'; falling back to source order",
                    frame.id
                ),
                frame.source_span,
                Some(frame.id.clone()),
            ));
        }
        Some(LayoutKind::Column | LayoutKind::Row) | None => {}
    }

    let opacity = parent_opacity * frame.opacity.unwrap_or(1.0);
    let style_ref = frame.style.as_deref();
    let bg = cx.color(frame.fill.as_ref(), style_ref, "fill", opacity);
    let border_color = cx.color(frame.stroke.as_ref(), style_ref, "stroke", opacity);
    let border_w = cx
        .dim(frame.stroke_width.as_ref(), style_ref, "stroke-width")
        .unwrap_or(1.0)
        .max(0.0);
    let radius = cx
        .dim(frame.radius.as_ref(), style_ref, "radius")
        .unwrap_or(0.0)
        .max(0.0);
    let pad = resolve_padding(&frame.container, style_ref, cx.style_map, cx.resolved);
    let gap = resolve_gap(&frame.container, style_ref, cx.style_map, cx.resolved);

    let visible_children = frame.children.iter().filter(|n| is_visible_body_node(n));

    let mut inner = String::new();
    if matches!(frame.layout, Some(LayoutKind::Row)) {
        let valign = match frame.container.align.as_ref() {
            Some(LayoutAlign::Center) => "middle",
            Some(LayoutAlign::End) => "bottom",
            Some(LayoutAlign::Start | LayoutAlign::Stretch | LayoutAlign::Unknown(_)) | None => {
                "top"
            }
        };
        inner.push_str(
            "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;\"><tr>",
        );
        let mut emitted_any = false;
        for child in visible_children {
            if matches!(node_layout_position(child), Some(LayoutPosition::Absolute)) {
                emit_absolute_overlap(child, &mut cx.diagnostics);
            }
            let child_html = render_node(cx, child, None, opacity);
            if child_html.is_empty() {
                continue;
            }
            if emitted_any && gap > 0.0 {
                let g = format_num(gap);
                let _ = write!(
                    inner,
                    "<td width=\"{g}\" style=\"width:{g}px;font-size:1px;line-height:1px;\">&nbsp;</td>"
                );
            }
            let w_attr = node_declared_width_px(child, cx.resolved)
                .map(|w| {
                    let ws = format_num(w);
                    format!(
                        " width=\"{ws}\" style=\"width:{ws}px;padding:0;vertical-align:{valign};\""
                    )
                })
                .unwrap_or_else(|| format!(" style=\"padding:0;vertical-align:{valign};\""));
            let _ = write!(inner, "<td valign=\"{valign}\"{w_attr}>{child_html}</td>");
            emitted_any = true;
        }
        inner.push_str("</tr></table>");
    } else {
        inner.push_str(
            "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;\">",
        );
        let mut emitted_any = false;
        for child in visible_children {
            if matches!(node_layout_position(child), Some(LayoutPosition::Absolute)) {
                emit_absolute_overlap(child, &mut cx.diagnostics);
            }
            let child_html = render_node(cx, child, None, opacity);
            if child_html.is_empty() {
                continue;
            }
            if emitted_any && gap > 0.0 {
                let g = format_num(gap);
                let _ = write!(
                    inner,
                    "<tr><td height=\"{g}\" style=\"height:{g}px;line-height:{g}px;font-size:1px;mso-line-height-rule:exactly;\">&nbsp;</td></tr>"
                );
            }
            let _ = write!(
                inner,
                "<tr><td style=\"padding:0;margin:0;\">{child_html}</td></tr>"
            );
            emitted_any = true;
        }
        inner.push_str("</table>");
    }

    let mut td_style = String::new();
    if let Some(bg_color) = bg {
        let _ = write!(td_style, "background-color:{bg_color};");
    }
    if let Some(bc) = border_color
        && border_w > 0.0
    {
        let _ = write!(td_style, "border:{}px solid {bc};", format_num(border_w));
    }
    if radius > 0.0 {
        let _ = write!(td_style, "border-radius:{}px;", format_num(radius));
    }
    if !pad.is_zero() {
        let _ = write!(
            td_style,
            "padding:{}px {}px {}px {}px;",
            format_num(pad.top),
            format_num(pad.right),
            format_num(pad.bottom),
            format_num(pad.left)
        );
    }

    if td_style.is_empty() {
        inner
    } else {
        format!(
            "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;\"><tr><td style=\"{td_style}\">{inner}</td></tr></table>"
        )
    }
}

fn render_group(
    cx: &mut CompileCtx<'_>,
    group: &GroupNode,
    inherited_style: Option<&str>,
    parent_opacity: f64,
) -> String {
    let opacity = parent_opacity * group.opacity.unwrap_or(1.0);
    let mut rows = String::new();
    for child in &group.children {
        if !is_visible_body_node(child) {
            continue;
        }
        let html = render_node(cx, child, inherited_style, opacity);
        if !html.is_empty() {
            let _ = write!(
                rows,
                "<tr><td style=\"padding:0;margin:0;\">{html}</td></tr>"
            );
        }
    }
    if rows.is_empty() {
        String::new()
    } else {
        format!(
            "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;\">{rows}</table>"
        )
    }
}

fn render_text(
    cx: &mut CompileCtx<'_>,
    text: &TextNode,
    inherited_style: Option<&str>,
    parent_opacity: f64,
) -> String {
    if let Some(cta) = detect_text_cta(text, cx.style_map, cx.resolved) {
        return render_cta_html(&cta);
    }

    let opacity = parent_opacity * text.opacity.unwrap_or(1.0);
    let style_ref = text.style.as_deref().or(inherited_style);

    let dir = match text.direction.as_deref() {
        Some("rtl") => "rtl",
        Some("ltr") => "ltr",
        _ => "auto",
    };

    let mut p_style = String::from("margin:0;");
    if let Some(align) = resolve_h_align(text.align.as_deref(), style_ref, cx.style_map) {
        let _ = write!(p_style, "text-align:{align};");
    }
    if let Some(family) = resolve_font_family(
        text.font_family.as_ref(),
        style_ref,
        cx.style_map,
        cx.resolved,
    ) {
        let _ = write!(p_style, "font-family:{family};");
    }
    if let Some(size) = cx.dim(text.font_size.as_ref(), style_ref, "font-size") {
        let _ = write!(p_style, "font-size:{}px;", format_num(size));
    }
    if let Some(weight) = resolve_font_weight(
        text.font_weight.as_ref(),
        style_ref,
        cx.style_map,
        cx.resolved,
    ) {
        let _ = write!(p_style, "font-weight:{weight};");
    }
    if let Some(lh) = resolve_line_height_css(style_ref, cx.style_map, cx.resolved) {
        let _ = write!(p_style, "line-height:{lh};");
    }
    if let Some(color) = cx.color(text.fill.as_ref(), style_ref, "fill", opacity) {
        let _ = write!(p_style, "color:{color};");
    }
    if let Some(ls) = cx.dim(text.letter_spacing.as_ref(), style_ref, "letter-spacing") {
        let _ = write!(p_style, "letter-spacing:{}px;", format_num(ls));
    }

    let mut content = String::new();
    for span in &text.spans {
        let escaped = escape_html(&span.text).replace('\n', "<br>");
        let mut span_css = String::new();
        let span_color = cx.color(span.fill.as_ref(), None, "fill", opacity);
        if let Some(c) = span_color.as_deref() {
            let _ = write!(span_css, "color:{c};");
        }
        if let Some(bg) = cx.color(span.highlight.as_ref(), None, "highlight", opacity) {
            let _ = write!(span_css, "background-color:{bg};padding:0 2px;");
        }
        if let Some(fw) =
            resolve_font_weight(span.font_weight.as_ref(), None, cx.style_map, cx.resolved)
        {
            let _ = write!(span_css, "font-weight:{fw};");
        }
        if span.italic == Some(true) {
            span_css.push_str("font-style:italic;");
        }
        match (
            span.underline == Some(true),
            span.strikethrough == Some(true),
        ) {
            (true, true) => span_css.push_str("text-decoration:underline line-through;"),
            (true, false) => span_css.push_str("text-decoration:underline;"),
            (false, true) => span_css.push_str("text-decoration:line-through;"),
            (false, false) => {}
        }
        if let Some(ls) = cx.dim(span.letter_spacing.as_ref(), None, "letter-spacing") {
            let _ = write!(span_css, "letter-spacing:{}px;", format_num(ls));
        }

        let styled = if span.code == Some(true) {
            format!(
                "<code style=\"font-family:'Courier New',Courier,monospace;background-color:#f1f5f9;padding:1px 4px;border-radius:3px;{span_css}\">{escaped}</code>"
            )
        } else if !span_css.is_empty() {
            format!("<span style=\"{span_css}\">{escaped}</span>")
        } else {
            escaped
        };

        if let Some(raw_url) = span.link.as_deref() {
            if let Some(safe_url) = sanitize_url(raw_url) {
                let link_color = span_color.as_deref().unwrap_or("#2563eb");
                let _ = write!(
                    content,
                    "<a href=\"{}\" style=\"color:{link_color};text-decoration:underline;\">{styled}</a>",
                    escape_html(safe_url)
                );
            } else {
                cx.diagnostics.push(Diagnostic::warning(
                    "email.unsafe_url",
                    format!(
                        "text '{}' link '{}' uses a disallowed URL scheme or control characters and was stripped",
                        text.id, raw_url
                    ),
                    text.source_span,
                    Some(text.id.clone()),
                ));
                content.push_str(&styled);
            }
        } else {
            content.push_str(&styled);
        }
    }

    format!("<p dir=\"{dir}\" style=\"{p_style}\">{content}</p>")
}

fn render_image(cx: &mut CompileCtx<'_>, img: &ImageNode) -> String {
    let preloaded = cx.assets.get(&img.asset);
    let src = if cx.opts.inline_images_as_cid
        && let Some(asset) = preloaded
    {
        if let Some(existing) = cx.asset_cids.get(&img.asset) {
            format!("cid:{existing}")
        } else {
            let assigned = assign_unique_cid(&img.asset, &cx.attached_cids);
            cx.attached_cids.insert(assigned.clone());
            cx.asset_cids.insert(img.asset.clone(), assigned.clone());
            cx.attachments.push(EmailAttachment {
                cid: assigned.clone(),
                mime: asset.mime.clone(),
                bytes: asset.bytes.clone(),
            });
            format!("cid:{assigned}")
        }
    } else {
        let candidate = cx
            .doc
            .assets
            .assets
            .iter()
            .find(|a| a.id == img.asset)
            .map(|a| a.src.as_str())
            .unwrap_or(img.asset.as_str());
        if let Some(safe) = sanitize_image_url(candidate) {
            escape_html(safe)
        } else {
            cx.diagnostics.push(Diagnostic::warning(
                "email.unsafe_url",
                format!(
                    "image '{}' asset source '{}' is not an allowlisted URL and no CID attachment was embedded",
                    img.id, candidate
                ),
                img.source_span,
                Some(img.id.clone()),
            ));
            return String::new();
        }
    };

    let alt = escape_html(img.name.as_deref().unwrap_or(""));
    let w_px = cx
        .dim(img.w.as_ref(), img.style.as_deref(), "w")
        .or_else(|| preloaded.and_then(|a| a.width.map(f64::from)));
    let h_px = cx
        .dim(img.h.as_ref(), img.style.as_deref(), "h")
        .or_else(|| preloaded.and_then(|a| a.height.map(f64::from)));

    let w_attr = w_px
        .filter(|w| *w > 0.0)
        .map(|w| format!(" width=\"{}\"", format_num(w)))
        .unwrap_or_default();
    let h_attr = h_px
        .filter(|h| *h > 0.0)
        .map(|h| format!(" height=\"{}\"", format_num(h)))
        .unwrap_or_default();

    format!(
        "<img src=\"{src}\" alt=\"{alt}\"{w_attr}{h_attr} style=\"display:block;border:0;max-width:100%;height:auto;\">"
    )
}

fn render_line(cx: &mut CompileCtx<'_>, line: &LineNode, parent_opacity: f64) -> String {
    let opacity = parent_opacity * line.opacity.unwrap_or(1.0);
    let style_ref = line.style.as_deref();
    let color = cx
        .color(line.stroke.as_ref(), style_ref, "stroke", opacity)
        .unwrap_or_else(|| "#e2e8f0".to_owned());
    let width = cx
        .dim(line.stroke_width.as_ref(), style_ref, "stroke-width")
        .unwrap_or(1.0)
        .max(1.0);

    format!(
        "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;\"><tr><td style=\"padding:8px 0;margin:0;\"><table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"100%\" style=\"width:100%;\"><tr><td style=\"border-top:{}px solid {color};font-size:1px;line-height:1px;height:1px;\">&nbsp;</td></tr></table></td></tr></table>",
        format_num(width)
    )
}

fn render_rect(cx: &mut CompileCtx<'_>, rect: &RectNode, parent_opacity: f64) -> String {
    let opacity = parent_opacity * rect.opacity.unwrap_or(1.0);
    let style_ref = rect.style.as_deref();
    let fill = cx.color(rect.fill.as_ref(), style_ref, "fill", opacity);
    let stroke = cx.color(rect.stroke.as_ref(), style_ref, "stroke", opacity);
    let stroke_w = cx
        .dim(rect.stroke_width.as_ref(), style_ref, "stroke-width")
        .unwrap_or(1.0)
        .max(0.0);
    let radius = cx
        .dim(rect.radius.as_ref(), style_ref, "radius")
        .unwrap_or(0.0)
        .max(0.0);
    let h = cx
        .dim(rect.h.as_ref(), style_ref, "h")
        .unwrap_or(16.0)
        .max(1.0);
    let w = cx.dim(rect.w.as_ref(), style_ref, "w");

    let h_str = format_num(h);
    let w_attr = w
        .filter(|v| *v > 0.0)
        .map(format_num)
        .unwrap_or_else(|| "100%".to_owned());
    let w_css = w
        .filter(|v| *v > 0.0)
        .map(|v| format!("width:{}px;", format_num(v)))
        .unwrap_or_else(|| "width:100%;".to_owned());

    let mut td_style = format!("height:{h_str}px;line-height:{h_str}px;font-size:1px;");
    if let Some(bg) = fill {
        let _ = write!(td_style, "background-color:{bg};");
    }
    if let Some(bc) = stroke
        && stroke_w > 0.0
    {
        let _ = write!(td_style, "border:{}px solid {bc};", format_num(stroke_w));
    }
    if radius > 0.0 {
        let _ = write!(td_style, "border-radius:{}px;", format_num(radius));
    }

    format!(
        "<table role=\"presentation\" border=\"0\" cellpadding=\"0\" cellspacing=\"0\" width=\"{w_attr}\" style=\"{w_css}\"><tr><td height=\"{h_str}\" style=\"{td_style}\">&nbsp;</td></tr></table>"
    )
}
