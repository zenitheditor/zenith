//! Exact base-10 / minor-unit aggregates for paginated table slices.
//!
//! All arithmetic runs in `i128` (never `f64`) over bound data values, never
//! over formatted display text. Each column aggregates either monetary amounts
//! (`Money`, homogeneous ISO 4217 currency) or plain fixed-scale decimals
//! (`Decimal`, homogeneous scale such as hours, quantity, or days). Mixing
//! kinds, currencies, or scales in one column is rejected explicitly.

mod collect;
mod document;
mod format;
mod math;

pub(in crate::compile) use document::compute_document_table_sums;
pub use format::format_bound_money;
pub use math::{
    BoundValue, SliceAggregate, SliceSums, compute_slice_aggregates, compute_slice_sums,
    verify_aggregate_total, verify_total,
};
