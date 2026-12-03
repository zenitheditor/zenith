//! Pure logic for `zenith schema`.
//!
//! The public entry points operate entirely on static schema data — no
//! filesystem I/O.  The caller (dispatch) is responsible for printing the
//! returned string and mapping the exit code.
//!
//! Wiring only: the submodules carry the surface logic.
//! - `listings`: the node/op/token catalog listing surfaces.
//! - `surfaces`: the page/asset/document, variant, and diagnostics surfaces.
//! - `brand`: the brand-kit, markdown-block, and style surfaces.
//! - `defaults`: the per-kind default-style block surface.
//! - `motion`: the motion grammar and export support.
//! - `write`: the one-read guide to writing a document.
//! - `common`: the shared attribute-table formatter.

mod brand;
mod common;
mod defaults;
mod listings;
mod motion;
mod surfaces;
mod write;

#[cfg(test)]
mod tests;

pub use brand::{block, brand, style};
pub use defaults::defaults;
pub use listings::{
    node_detail, node_detail_with, nodes, op_detail, ops, overview, token_detail, tokens,
};
pub use motion::motion;
pub use surfaces::{asset, diagnostics, diagnostics_matching, document, page, ports, variant};
pub use write::write;
