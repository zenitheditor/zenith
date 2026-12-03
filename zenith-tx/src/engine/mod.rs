//! Transaction engine: [`run_transaction`] and all per-op application logic.
//!
//! This module is pure: it performs no file I/O and does not mutate the input
//! document (it works on a clone). Dry-run vs. apply is the caller's concern.

mod anchor;
mod asset;
mod defaults;
mod dispatch;
mod fill_rule;
mod find_replace;
mod flags;
mod geometry;
mod instance_override;
mod layout;
mod lock;
mod motion;
mod node_props;
mod path;
mod pattern;
pub mod query;
pub(crate) mod range;
mod recipe;
mod run;
mod space;
pub(crate) mod structure;
mod style;
mod text_outline;
mod token;
mod tree;
mod unknown_hint;

pub use node_props::{NODE_TOKEN_PROPERTIES, node_token_properties};
pub use run::run_transaction;
pub use text_outline::{
    SCENE_TEXT_OUTLINE_FAILED, TextOutlineRequest, apply_text_outline_paths,
    check_text_outline_source, reject_text_outline,
};

// Internal re-exports so sibling submodules can reach shared helpers via
// `super::`, exactly as before the split.
pub(crate) use lock::op_lock_targets;
use run::{finish_candidate, format_source};
pub(crate) use tree::find_node_any_shared;
use tree::{
    clear_placeholder, find_node_any_mut, find_node_shared, px, record_affected, root_entries,
    root_entries_mut, root_index_of, root_lists, root_lists_mut, subtree_contains,
};
