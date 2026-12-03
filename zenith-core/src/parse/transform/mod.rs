//! KDL-node-tree → Zenith AST transform.
//!
//! All fallible helpers return `Result<_, ParseError>` so no `.unwrap()` or
//! `.expect()` appears anywhere in this module tree.
//!
//! Wiring only: submodules carry the logic, grouped by node cohesion.
//! - `helpers`: shared span/value-extraction helpers.
//! - `document`: the top-level `transform` entry plus the document-level
//!   structural blocks (project/assets/libraries/.../pages).
//! - `tokens`: the `tokens { … }` and `styles { … }` blocks.
//! - `defaults`: the document- and page-scope `defaults { … }` blocks.
//! - `node`: the per-node-kind dispatch edge (`node::transform_node`).
//! - `page`: `page { … }` block transform and `PAGE_KNOWN_PROPS`.
//! - `pattern`: `pattern` node transform.
//! - `chart`: `chart` node transform.
//! - `leaf`/`container`/`special`: the renderable node transforms.
//! - `layout`: auto-layout item and frame container attributes.
//! - `unsupported`/`unknown_children`: capture of dropped child nodes (renderable
//!   nodes and structural blocks respectively).

mod block_style;
mod chart;
mod container;
mod defaults;
mod document;
mod effect;
mod helpers;
mod kerning;
mod layout;
mod leaf;
mod motion;
mod node;
mod page;
mod pattern;
mod special;
mod tokens;
mod unknown_children;
mod unsupported;

pub use document::transform;
pub(crate) use document::{
    ASSET_KNOWN_PROPS, DOCUMENT_KNOWN_PROPS, transform_brand_contract, transform_diagnostic_policy,
};
pub(crate) use helpers::known_props_for_kind;
pub(crate) use page::PAGE_KNOWN_PROPS;
pub(crate) use unknown_children::check_config_document;
