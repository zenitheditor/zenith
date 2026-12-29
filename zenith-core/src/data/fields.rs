//! Serializable template field schema returned by document field discovery.

use serde::{Deserialize, Serialize};

/// Expected value kind of a template data binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateFieldKind {
    Text,
    Number,
    Currency,
    Percent,
    Color,
    Dimension,
    Url,
    List,
}

/// One data field referenced by a Zenith template, in stable path order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateField {
    /// Dot-separated binding path (e.g. `"user.name"`, `"items"`).
    pub path: String,
    /// Primary expected kind (order-independent: sorted enum order, preferring
    /// non-`Text` when multiple kinds are used).
    pub kind: TemplateFieldKind,
    /// All distinct kinds used by bindings referencing this field path, sorted
    /// in stable enum order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<TemplateFieldKind>,
    /// Whether the field is required for Delivery mode (currently always `true`).
    pub required: bool,
    /// Sorted, deduplicated node ids referencing this field.
    pub node_ids: Vec<String>,
    /// Nested item fields for `repeat` list bindings (`List` only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_fields: Vec<TemplateField>,
}
