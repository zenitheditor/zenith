//! Single-walk data-binding discovery returning a stable, serializable list
//! of [`TemplateField`]s used by a document, and powering `scan_for_data_refs*`
//! from the same exhaustive walk.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{
    DataFormat, Document, Node, PropertyValue, TableNode, TemplateField, TemplateFieldKind,
    TextSpan,
};

use super::super::imports::ImportGraph;
use super::reach::compute_reachable;

#[derive(Default)]
struct FieldAcc {
    entries: BTreeMap<String, AccEntry>,
}

struct AccEntry {
    kinds: BTreeSet<TemplateFieldKind>,
    required: bool,
    node_ids: BTreeSet<String>,
    items: BTreeMap<String, AccEntry>,
}

impl AccEntry {
    fn new(kind: TemplateFieldKind) -> Self {
        let mut kinds = BTreeSet::new();
        kinds.insert(kind);
        Self {
            kinds,
            required: true,
            node_ids: BTreeSet::new(),
            items: BTreeMap::new(),
        }
    }

    fn into_field(self, path: String) -> TemplateField {
        let kinds: Vec<TemplateFieldKind> = self.kinds.into_iter().collect();
        // Order-independent primary kind: sorted enum order, preferring non-Text.
        let kind = kinds
            .iter()
            .copied()
            .find(|k| *k != TemplateFieldKind::Text)
            .unwrap_or(TemplateFieldKind::Text);
        TemplateField {
            path,
            kind,
            kinds,
            required: self.required,
            node_ids: self.node_ids.into_iter().collect(),
            item_fields: self
                .items
                .into_iter()
                .map(|(ipath, ie)| ie.into_field(ipath))
                .collect(),
        }
    }
}

impl FieldAcc {
    fn record(
        &mut self,
        path: &str,
        kind: TemplateFieldKind,
        node_id: &str,
        list_scope: Option<&str>,
    ) {
        if let Some(list_key) = list_scope
            && let Some(item_path) = path.strip_prefix("item.")
        {
            let list_entry = self
                .entries
                .entry(list_key.to_owned())
                .or_insert_with(|| AccEntry::new(TemplateFieldKind::List));
            let item = list_entry
                .items
                .entry(item_path.to_owned())
                .or_insert_with(|| AccEntry::new(kind));
            item.kinds.insert(kind);
            item.node_ids.insert(node_id.to_owned());
            return;
        }
        let entry = self
            .entries
            .entry(path.to_owned())
            .or_insert_with(|| AccEntry::new(kind));
        entry.kinds.insert(kind);
        entry.node_ids.insert(node_id.to_owned());
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn into_vec(self) -> Vec<TemplateField> {
        self.entries
            .into_iter()
            .map(|(path, e)| e.into_field(path))
            .collect()
    }
}

/// Whether `doc` contains any data binding on any page (reuses the single walk).
pub(in crate::compile) fn scan_for_data_refs(doc: &Document) -> bool {
    let mut acc = FieldAcc::default();
    collect_doc_fields(doc, None, &mut acc);
    !acc.is_empty()
}

/// Collect every data binding reachable from `doc`'s pages and masters
/// (following local component instances), in stable path order.
#[must_use]
pub fn document_fields(doc: &Document) -> Vec<TemplateField> {
    let reachable = compute_reachable(doc, None);
    let mut acc = FieldAcc::default();
    collect_doc_fields(doc, Some(&reachable.local_components), &mut acc);
    acc.into_vec()
}

/// Like [`document_fields`], also traversing imported components reachable from
/// `doc`'s pages and masters via `imports`.
#[must_use]
pub fn document_fields_with_imports(
    doc: &Document,
    imports: &ImportGraph<'_>,
) -> Vec<TemplateField> {
    let reachable = compute_reachable(doc, Some(imports));
    let mut acc = FieldAcc::default();
    collect_doc_fields(doc, Some(&reachable.local_components), &mut acc);
    for (imp_id, imp_doc) in imports.documents() {
        if let Some(comp_ids) = reachable.imported_components.get(imp_id) {
            for comp in &imp_doc.components {
                if comp_ids.contains(&comp.id) {
                    for node in &comp.children {
                        visit_node(node, None, &mut acc);
                    }
                }
            }
        }
    }
    acc.into_vec()
}

fn collect_doc_fields(
    doc: &Document,
    reachable_components: Option<&BTreeSet<String>>,
    acc: &mut FieldAcc,
) {
    for page in &doc.body.pages {
        if let Some(PropertyValue::DataRef(path)) = &page.background {
            acc.record(path, TemplateFieldKind::Color, &page.id, None);
        }
        for node in &page.children {
            visit_node(node, None, acc);
        }
    }
    for master in &doc.masters {
        for node in &master.children {
            visit_node(node, None, acc);
        }
    }
    if let Some(ids) = reachable_components {
        for comp in &doc.components {
            if ids.contains(&comp.id) {
                for node in &comp.children {
                    visit_node(node, None, acc);
                }
            }
        }
    }
}

fn visit_prop(
    prop: &Option<PropertyValue>,
    kind: TemplateFieldKind,
    node_id: &str,
    scope: Option<&str>,
    acc: &mut FieldAcc,
) {
    if let Some(PropertyValue::DataRef(path)) = prop {
        acc.record(path, kind, node_id, scope);
    }
}

fn visit_spans(spans: &[TextSpan], node_id: &str, scope: Option<&str>, acc: &mut FieldAcc) {
    for span in spans {
        if let Some(path) = span.data_ref.as_deref() {
            let kind = match &span.data_format {
                Some(DataFormat::Currency { .. }) => TemplateFieldKind::Currency,
                Some(DataFormat::Percent { .. }) => TemplateFieldKind::Percent,
                Some(DataFormat::Number { .. }) => TemplateFieldKind::Number,
                Some(DataFormat::Date { .. }) => TemplateFieldKind::Text,
                None => TemplateFieldKind::Text,
            };
            acc.record(path, kind, node_id, scope);
        }
        if let Some(path) = span.link_ref.as_deref() {
            acc.record(path, TemplateFieldKind::Url, node_id, scope);
        }
    }
}

/// Exhaustive over [`Node`] so any new node kind forces a compile error here.
fn visit_node(node: &Node, scope: Option<&str>, acc: &mut FieldAcc) {
    match node {
        Node::Rect(n) => {
            for p in [
                &n.fill,
                &n.stroke,
                &n.border_top,
                &n.border_bottom,
                &n.border_left,
                &n.border_right,
                &n.stroke_outer,
            ] {
                visit_prop(p, TemplateFieldKind::Color, &n.id, scope, acc);
            }
            for p in [
                &n.radius,
                &n.radius_tl,
                &n.radius_tr,
                &n.radius_br,
                &n.radius_bl,
                &n.stroke_width,
                &n.border_width,
                &n.stroke_outer_width,
            ] {
                visit_prop(p, TemplateFieldKind::Dimension, &n.id, scope, acc);
            }
        }
        Node::Ellipse(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.rx, TemplateFieldKind::Dimension, &n.id, scope, acc);
            visit_prop(&n.ry, TemplateFieldKind::Dimension, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Line(n) => {
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Text(n) => {
            for p in [&n.fill, &n.stroke, &n.contrast_bg] {
                visit_prop(p, TemplateFieldKind::Color, &n.id, scope, acc);
            }
            visit_prop(&n.font_family, TemplateFieldKind::Text, &n.id, scope, acc);
            for p in [
                &n.font_size,
                &n.font_size_min,
                &n.letter_spacing,
                &n.stroke_width,
            ] {
                visit_prop(p, TemplateFieldKind::Dimension, &n.id, scope, acc);
            }
            visit_spans(&n.spans, &n.id, scope, acc);
        }
        Node::Code(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.font_family, TemplateFieldKind::Text, &n.id, scope, acc);
            visit_prop(
                &n.font_size,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
            visit_prop(
                &n.letter_spacing,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Polygon(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Polyline(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Path(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Image(n) => {
            for p in [&n.shadow, &n.filter, &n.mask] {
                visit_prop(p, TemplateFieldKind::Text, &n.id, scope, acc);
            }
            visit_prop(
                &n.clip_radius,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Field(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.font_family, TemplateFieldKind::Text, &n.id, scope, acc);
            visit_prop(
                &n.font_size,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Footnote(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.font_family, TemplateFieldKind::Text, &n.id, scope, acc);
            visit_prop(
                &n.font_size,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
            visit_spans(&n.spans, &n.id, scope, acc);
        }
        Node::Toc(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.font_family, TemplateFieldKind::Text, &n.id, scope, acc);
            visit_prop(
                &n.font_size,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
        }
        Node::Shape(n) => {
            visit_prop(&n.fill, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
            visit_prop(&n.radius, TemplateFieldKind::Dimension, &n.id, scope, acc);
            visit_prop(&n.padding, TemplateFieldKind::Dimension, &n.id, scope, acc);
            visit_spans(&n.spans, &n.id, scope, acc);
        }
        Node::Connector(n) => {
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
            visit_prop(
                &n.stroke_width,
                TemplateFieldKind::Dimension,
                &n.id,
                scope,
                acc,
            );
            visit_spans(&n.spans, &n.id, scope, acc);
        }
        Node::Pattern(n) => {
            for p in [
                &n.fill,
                &n.stroke,
                &n.border_top,
                &n.border_bottom,
                &n.border_left,
                &n.border_right,
                &n.stroke_outer,
            ] {
                visit_prop(p, TemplateFieldKind::Color, &n.id, scope, acc);
            }
            for p in [
                &n.radius,
                &n.radius_tl,
                &n.radius_tr,
                &n.radius_br,
                &n.radius_bl,
                &n.stroke_width,
                &n.border_width,
                &n.stroke_outer_width,
            ] {
                visit_prop(p, TemplateFieldKind::Dimension, &n.id, scope, acc);
            }
            visit_node(&n.motif, scope, acc);
        }
        Node::Chart(n) => {
            for p in [
                &n.fill,
                &n.stroke,
                &n.border_top,
                &n.border_bottom,
                &n.border_left,
                &n.border_right,
                &n.stroke_outer,
                &n.value_color,
            ] {
                visit_prop(p, TemplateFieldKind::Color, &n.id, scope, acc);
            }
            for p in [
                &n.radius,
                &n.radius_tl,
                &n.radius_tr,
                &n.radius_br,
                &n.radius_bl,
                &n.stroke_width,
                &n.border_width,
                &n.stroke_outer_width,
            ] {
                visit_prop(p, TemplateFieldKind::Dimension, &n.id, scope, acc);
            }
            for pv in &n.label_colors {
                if let PropertyValue::DataRef(path) = pv {
                    acc.record(path, TemplateFieldKind::Color, &n.id, scope);
                }
            }
            for pv in &n.slice_colors {
                if let PropertyValue::DataRef(path) = pv {
                    acc.record(path, TemplateFieldKind::Color, &n.id, scope);
                }
            }
            for s in &n.series {
                visit_prop(&s.color, TemplateFieldKind::Color, &n.id, scope, acc);
                visit_prop(&s.label_color, TemplateFieldKind::Color, &n.id, scope, acc);
                if let Some(key) = s.data_ref.as_deref() {
                    acc.record(key, TemplateFieldKind::List, &n.id, scope);
                }
            }
        }
        Node::Light(n) => {
            for p in [&n.x, &n.y, &n.radius] {
                visit_prop(p, TemplateFieldKind::Dimension, &n.id, scope, acc);
            }
            visit_prop(&n.color, TemplateFieldKind::Color, &n.id, scope, acc);
        }
        Node::Mesh(n) => {
            for p in [
                &n.x,
                &n.y,
                &n.w,
                &n.h,
                &n.vanishing_x,
                &n.vanishing_y,
                &n.extend,
                &n.stroke_width,
                &n.stroke_dash,
                &n.stroke_gap,
            ] {
                visit_prop(p, TemplateFieldKind::Dimension, &n.id, scope, acc);
            }
            visit_prop(&n.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
        }
        Node::Frame(n) => {
            for child in &n.children {
                visit_node(child, scope, acc);
            }
        }
        Node::Group(n) => {
            for child in &n.children {
                visit_node(child, scope, acc);
            }
        }
        Node::Instance(n) => {
            for ov in &n.overrides {
                visit_prop(&ov.fill, TemplateFieldKind::Color, &n.id, scope, acc);
                visit_prop(&ov.stroke, TemplateFieldKind::Color, &n.id, scope, acc);
                visit_prop(
                    &ov.stroke_width,
                    TemplateFieldKind::Dimension,
                    &n.id,
                    scope,
                    acc,
                );
                if let Some(spans) = &ov.spans {
                    visit_spans(spans, &n.id, scope, acc);
                }
            }
        }
        Node::Table(n) => visit_table(n, scope, acc),
        Node::Unknown(n) => {
            for child in &n.children {
                visit_node(child, scope, acc);
            }
        }
    }
}

fn visit_table(n: &TableNode, outer_scope: Option<&str>, acc: &mut FieldAcc) {
    for p in [&n.fill, &n.border, &n.header_fill] {
        visit_prop(p, TemplateFieldKind::Color, &n.id, outer_scope, acc);
    }
    for p in [&n.gap, &n.cell_padding, &n.border_width] {
        visit_prop(p, TemplateFieldKind::Dimension, &n.id, outer_scope, acc);
    }
    for row in &n.rows {
        let row_scope = row
            .repeat
            .as_deref()
            .or(row.group_header.as_deref())
            .or(row.group_footer.as_deref())
            .or(outer_scope);
        if let Some(key) = row.repeat.as_deref() {
            acc.record(key, TemplateFieldKind::List, &n.id, outer_scope);
            if let Some(group_by) = row.group_by.as_deref()
                && !group_by.is_empty()
            {
                acc.record(
                    &format!("item.{group_by}"),
                    TemplateFieldKind::Text,
                    &n.id,
                    Some(key),
                );
            }
        }
        for cell in &row.cells {
            visit_prop(&cell.fill, TemplateFieldKind::Color, &n.id, row_scope, acc);
            visit_prop(
                &cell.border,
                TemplateFieldKind::Color,
                &n.id,
                row_scope,
                acc,
            );
            visit_prop(
                &cell.border_width,
                TemplateFieldKind::Dimension,
                &n.id,
                row_scope,
                acc,
            );
            for child in &cell.children {
                visit_node(child, row_scope, acc);
            }
        }
    }
}
