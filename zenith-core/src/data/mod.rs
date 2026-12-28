//! Runtime data-binding support.
//!
//! Provides [`DataContext`] (a flat `BTreeMap<String, String>` of named field
//! values, plus a `BTreeMap<String, Vec<String>>` of named array columns) and
//! the [`DataFormat`] / [`format_data_value`] formatter that turns raw field
//! strings into locale-styled display strings deterministically.

use std::collections::{BTreeMap, BTreeSet};

pub mod fields;
pub mod format;
pub mod lang;
#[cfg(feature = "link-policy")]
pub mod link_policy;

pub use fields::{TemplateField, TemplateFieldKind};
pub use format::{DataFormat, format_data_value, try_format_data_value};
pub use lang::{TextDirection, resolve_direction, validate_bcp47};
#[cfg(feature = "link-policy")]
pub use link_policy::{LinkPolicy, LinkValidationError};

/// Controls how missing, null, or invalid data bindings are handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataMode {
    /// Preserve authored fallback text/values and emit advisories.
    #[default]
    Preview,
    /// Fail with un-silenceable `Error` diagnostics and return no artifact.
    Delivery,
}

/// Original JSON/source kind of a data value, retained for strict Delivery
/// validation without changing Preview's flat string lookup behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataValueKind {
    Null,
    Bool,
    Number,
    String,
    Array,
    Object,
}

/// Named data fields and ordered array columns available at scene-compile time.
///
/// `fields` holds scalar bindings keyed by dot-separated path (e.g.
/// `"revenue.total"`). `arrays` holds ordered sequences of raw element strings
/// keyed by name (e.g. `"sales"` → `["12", "18", "15"]`), populated from JSON
/// array values and CSV column columns.
///
/// Both maps use [`BTreeMap`] for deterministic iteration order on the render
/// path. No `HashMap`, no randomness, no time.
#[derive(Debug, Clone, Default)]
pub struct DataContext {
    /// Scalar field map. Keyed by dotted path, value is the raw string.
    pub fields: BTreeMap<String, String>,
    /// Array column map. Keyed by name, value is the ordered raw element strings.
    pub arrays: BTreeMap<String, Vec<String>>,
    /// Row-list map. Keyed by name, value is an ordered list of row maps.
    pub rows: BTreeMap<String, Vec<BTreeMap<String, String>>>,
    /// Scalar dot-paths whose source value was JSON `null`.
    /// Preview keeps `""` in `fields`; Delivery rejects these as errors.
    pub null_fields: BTreeSet<String>,
    /// Source value kind per dot-path (used in Delivery to distinguish objects,
    /// arrays, booleans, numbers, strings, and nulls).
    pub value_kinds: BTreeMap<String, DataValueKind>,
    /// Per-row null field names: `list_key -> row_index -> {field_name}`.
    pub null_row_fields: BTreeMap<String, BTreeMap<usize, BTreeSet<String>>>,
    /// Per-row value kinds: `list_key -> row_index -> field_name -> kind`.
    pub row_value_kinds: BTreeMap<String, BTreeMap<usize, BTreeMap<String, DataValueKind>>>,
    /// Array keys containing `null` elements: `key -> {element_index}`.
    pub null_array_items: BTreeMap<String, BTreeSet<usize>>,
    /// Array keys containing non-scalar elements: `key -> element_index -> kind`.
    pub array_item_kinds: BTreeMap<String, BTreeMap<usize, DataValueKind>>,
    /// Maps each retained object row in `rows[key]` back to its original JSON
    /// array index (used when mixed arrays contain non-object elements).
    pub row_source_indices: BTreeMap<String, Vec<usize>>,
    /// Wrong-kind elements encountered in mixed JSON arrays, keyed by list path
    /// with `(original_index, kind)`.
    pub list_item_errors: BTreeMap<String, Vec<(usize, DataValueKind)>>,
}

impl DataContext {
    /// Look up a scalar field value by `path`.
    ///
    /// Returns `None` when the path is not present in this context.
    pub fn get(&self, path: &str) -> Option<&str> {
        self.fields.get(path).map(String::as_str)
    }

    /// Look up an ordered array column by `key`.
    ///
    /// Returns the element slice in source order, or `None` when the key is
    /// not present. Used by the data-binding pre-pass to populate
    /// `ChartSeries.values` from a `data-ref` binding.
    pub fn get_array(&self, key: &str) -> Option<&[String]> {
        self.arrays.get(key).map(Vec::as_slice)
    }

    /// Look up an ordered list of row maps by `key`.
    ///
    /// Returns the row slice in source order, or `None` when the key is not
    /// present.
    pub fn get_rows(&self, key: &str) -> Option<&[BTreeMap<String, String>]> {
        self.rows.get(key).map(Vec::as_slice)
    }

    /// Insert a row list under `key` and return `self` for builder chaining.
    pub fn with_rows(
        mut self,
        key: impl Into<String>,
        rows: Vec<BTreeMap<String, String>>,
    ) -> Self {
        self.rows.insert(key.into(), rows);
        self
    }

    /// True when `path` was explicitly JSON `null`.
    #[must_use]
    pub fn is_null(&self, path: &str) -> bool {
        self.null_fields.contains(path)
    }

    /// Recorded source kind for `path`, if populated by the loader.
    #[must_use]
    pub fn value_kind(&self, path: &str) -> Option<DataValueKind> {
        self.value_kinds.get(path).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_array_returns_slice_for_present_key() {
        let mut ctx = DataContext::default();
        ctx.arrays.insert(
            "sales".to_owned(),
            vec!["12".to_owned(), "18".to_owned(), "15".to_owned()],
        );
        let got: Vec<&str> = ctx
            .get_array("sales")
            .unwrap()
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(got, ["12", "18", "15"]);
    }

    #[test]
    fn get_array_returns_none_for_missing_key() {
        let ctx = DataContext::default();
        assert!(ctx.get_array("missing").is_none());
    }

    #[test]
    fn get_scalar_unaffected_by_arrays() {
        let mut ctx = DataContext::default();
        ctx.fields.insert("x".to_owned(), "hello".to_owned());
        ctx.arrays
            .insert("x".to_owned(), vec!["a".to_owned(), "b".to_owned()]);
        // Scalar and array can coexist under the same key without interference.
        assert_eq!(ctx.get("x"), Some("hello"));
        let got: Vec<&str> = ctx
            .get_array("x")
            .unwrap()
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(got, ["a", "b"]);
    }

    #[test]
    fn default_has_empty_arrays() {
        let ctx = DataContext::default();
        assert!(ctx.arrays.is_empty());
    }

    #[test]
    fn default_has_empty_rows() {
        let ctx = DataContext::default();
        assert!(ctx.rows.is_empty());
        assert!(ctx.get_rows("items").is_none());
    }

    #[test]
    fn get_rows_returns_slice_for_present_key() {
        let mut row1 = BTreeMap::new();
        row1.insert("name".to_owned(), "Widget".to_owned());
        row1.insert("qty".to_owned(), "2".to_owned());

        let mut ctx = DataContext::default();
        ctx.rows.insert("items".to_owned(), vec![row1.clone()]);

        let got = ctx.get_rows("items").unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0], row1);
    }

    #[test]
    fn get_rows_returns_none_for_missing_key() {
        let ctx = DataContext::default();
        assert!(ctx.get_rows("missing").is_none());
    }

    #[test]
    fn with_rows_sets_and_chains() {
        let mut row = BTreeMap::new();
        row.insert("id".to_owned(), "1".to_owned());
        let ctx = DataContext::default().with_rows("items", vec![row.clone()]);
        assert_eq!(ctx.get_rows("items"), Some(std::slice::from_ref(&row)));
    }

    #[test]
    fn rows_coexist_with_fields_and_arrays() {
        let mut row = BTreeMap::new();
        row.insert("k".to_owned(), "v".to_owned());
        let mut ctx = DataContext::default().with_rows("x", vec![row.clone()]);
        ctx.fields.insert("x".to_owned(), "scalar".to_owned());
        ctx.arrays.insert("x".to_owned(), vec!["a".to_owned()]);

        assert_eq!(ctx.get("x"), Some("scalar"));
        assert_eq!(
            ctx.get_array("x")
                .unwrap()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["a"]
        );
        assert_eq!(ctx.get_rows("x"), Some(std::slice::from_ref(&row)));
    }
}
