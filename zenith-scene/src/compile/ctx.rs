//! Shared immutable compile context threaded into [`compile_node`] and the
//! container / table / text / field compilers.
//!
//! [`NodeCtx`] bundles the read-only lookups every `compile_*` function
//! forwards down the node recursion. Bundling them into one `Copy` struct keeps
//! each signature short — the mutable `commands` / `diagnostics` sinks and the
//! per-subtree [`RenderCtx`](super::RenderCtx) cascade stay as explicit
//! parameters because they are not shared-immutable.
//!
//! Every field is a reference or a `Copy` value, so the struct is itself `Copy`
//! and forwards freely without clones.
//!
//! [`compile_node`]: super::compile_node

use std::collections::BTreeMap;

use zenith_core::RenderBudget;
use zenith_core::{BlockStyle, FontProvider, PageMotion, ResolvedToken, Style};
use zenith_layout::RustybuzzEngine;
use zenith_motion::NodeMotionState;

use crate::ir::Color;

use super::ComponentMap;
use super::anchor::AnchorMap;
use super::boxes::BoxRecorder;
use super::chain::ChainAssignments;
use super::field::FieldCtx;
use super::imports::ImportScopes;
use super::intrinsic::ImageSizes;
use super::markdown_resolve::MdBlockMap;
use super::table_flow::TableFlowAssignments;

/// Immutable, shared borrows threaded through every node compiler.
///
/// The container compilers (`compile_frame`, `compile_group`,
/// `compile_instance` and their flow/grid helpers), table emission, and the
/// node dispatcher all forward the same read-only lookups down the
/// recursion.
#[derive(Clone, Copy)]
pub(in crate::compile) struct NodeCtx<'a> {
    /// Resolved token table for dimension / color property resolution.
    pub(in crate::compile) resolved: &'a BTreeMap<String, ResolvedToken>,
    /// Style id → style lookup for the style cascade.
    pub(in crate::compile) style_map: &'a BTreeMap<&'a str, &'a Style>,
    /// Component definitions, for `instance` expansion.
    pub(in crate::compile) components: &'a ComponentMap<'a>,
    /// In-memory imported document scopes, for `instance source="…"` expansion.
    pub(in crate::compile) imports: &'a ImportScopes<'a>,
    /// Font provider used to shape text descendants.
    pub(in crate::compile) fonts: &'a dyn FontProvider,
    /// Shaping engine used to shape text descendants.
    pub(in crate::compile) engine: &'a RustybuzzEngine<'a>,
    /// Text-chain assignments cascaded into text descendants.
    pub(in crate::compile) chains: &'a ChainAssignments,
    /// Table-flow assignments cascaded into table descendants.
    pub(in crate::compile) flows: &'a TableFlowAssignments,
    /// Anchor map for `anchor`/`anchor_zone` derived placement.
    pub(in crate::compile) anchors: &'a AnchorMap,
    /// Per-page field context (page index, live area, footnote markers, …).
    pub(in crate::compile) field_ctx: &'a FieldCtx<'a>,
    /// Parsed block-level markdown, keyed by `text` node id. Empty when the
    /// document has no `format="markdown"` text nodes (byte-identical path).
    pub(in crate::compile) md_blocks: &'a MdBlockMap,
    /// Page-scope `block role="…"` style declarations (cascade tier 2).
    pub(in crate::compile) page_block_styles: &'a [BlockStyle],
    /// Document-body-scope `block role="…"` style declarations (cascade tier 3).
    pub(in crate::compile) doc_block_styles: &'a [BlockStyle],
    /// Intrinsic pixel size of each image / SVG asset, for auto-layout.
    pub(in crate::compile) image_sizes: &'a ImageSizes,
    /// Where `compile_node` records each node's final box; `None` outside
    /// [`super::PageCompiler::compiled_boxes`].
    pub(in crate::compile) boxes: Option<&'a BoxRecorder>,
    /// The solid colour the node draws over (see [`super::backdrop`]): the
    /// page background, replaced by each enclosing frame or table fill.
    pub(in crate::compile) backdrop: Color,
    /// When `true`, `compile_node` wraps each compiled node in
    /// [`crate::SceneCommand::BeginNode`] / [`crate::SceneCommand::EndNode`].
    pub(in crate::compile) emit_node_groups: bool,
    /// Optional page motion metadata for `BeginNode::motion_key` attribution.
    pub(in crate::compile) page_motion: Option<&'a PageMotion>,
    /// Evaluated per-node motion for `CompileOptions::motion_query`, with
    /// the pivot each node scales and rotates around.
    pub(in crate::compile) motion_states: Option<&'a MotionFrame<'a>>,
    /// Cooperative time/memory budget for this render.
    pub(in crate::compile) budget: &'a RenderBudget<'a>,
}

/// One evaluated motion frame of a page.
#[derive(Debug)]
pub(in crate::compile) struct MotionFrame<'a> {
    /// Evaluated motion state by node id.
    pub(in crate::compile) states: BTreeMap<String, NodeMotionState>,
    /// Each node's static box by id, in page px. Motion scale and rotation
    /// pivot on its center, shifted by the motion translation.
    pub(in crate::compile) boxes: &'a BTreeMap<String, zenith_motion::BoxBounds>,
    /// `lines` focus by code node id.
    pub(in crate::compile) lines: BTreeMap<String, zenith_motion::LineFocus>,
    /// `follow` offset `(dx, dy, angle_deg)` from each node's static center to
    /// its point on the path, by node id.
    pub(in crate::compile) follow: BTreeMap<String, (f64, f64, f64)>,
    /// `series` specs not fully shown, by chart node id.
    pub(in crate::compile) series: BTreeMap<String, Vec<zenith_motion::SeriesReveal>>,
}
