//! Data-binding pre-pass and single-walk field discovery.
//!
//! Split by concern so every file stays small and readable:
//! - `fields`: single exhaustive walk powering [`document_fields`],
//!   [`document_fields_with_imports`], and `scan_for_data_refs*`.
//! - `substitute`: mutating substitution under [`DataMode`](zenith_core::DataMode).
//! - `delivery`: strict Delivery-mode scalar checks, error diagnostics, and
//!   post-substitution link validation (spans + markdown blocks).

mod delivery;
mod fields;
mod reach;
mod substitute;
mod table_rows;

pub(super) use delivery::{validate_document_links_reachable, validate_md_blocks_links};
pub(super) use fields::scan_for_data_refs;
pub use fields::{document_fields, document_fields_with_imports};
pub(super) use reach::{ReachableSet, compute_reachable};
pub(super) use substitute::substitute_data_refs_reachable;
