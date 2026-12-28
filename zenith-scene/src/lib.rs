//! Backend-neutral scene IR and scene compilation for Zenith.
//!
//! Owns the display-list primitives (`FillRect`, `DrawGlyphRun`, `PushClip`,
//! etc.), scene compilation from a validated AST into a z-ordered display list,
//! opacity/visibility/clip resolution, and exclusion of non-printing nodes.
//!
//! This crate is the stable contract boundary that every future backend —
//! GPU, PDF, SVG export — will consume.
//!
//! # Module layout
//!
//! - `ir`      — scene IR types (`Scene`, `SceneCommand`, `Color`, `SceneGlyph`).
//! - `color`   — sRGB hex parsing → `Color`.
//! - `compile` — `compile(&Document, &dyn FontProvider) -> CompileResult`.
//! - `compile_page_with_imports` — compile one page with a caller-owned in-memory import graph.
//! - `layout` — the auto-layout engine that lowers row/column/grid frames to
//!   absolute geometry before compile; [`layout_boxes`] reports its boxes.
//! - `construction_overlay` — opt-in construction guide scene commands.
//! - `text_outline` — compiled glyph-run commands → editable compound paths.
//!
//! # Quick start
//!
//! ```rust
//! use zenith_scene::{Scene, SceneCommand, Color, Paint};
//!
//! let mut scene = Scene::new(640.0, 360.0);
//! scene.commands.push(SceneCommand::FillRect {
//!     x: 0.0, y: 0.0, w: 640.0, h: 360.0,
//!     paint: Paint::solid(Color::srgb(248, 250, 252, 255)),
//! });
//! let json = scene.to_json().expect("serializes");
//! assert!(json.contains("zenith-scene-v1"));
//! ```
//!
//! Compile a parsed document into a scene with
//! [`compile`](crate::compile::compile).

pub mod color;
pub mod compile;
pub mod construction_overlay;
pub mod email;
pub mod ir;
mod layout;
pub mod text_morph;
pub mod text_outline;

// Curated flat re-exports.
pub use compile::{
    Affine2, ClipShape, CompileOptions, CompileResult, CompiledBox, DocumentPrep, HitShape,
    ImportGraph, ImportedDocument, LayoutStats, PageCompiler, compile, compile_page,
    compile_page_with_imports, document_fields, document_fields_with_imports, hit_region, hit_test,
    hit_test_within, layout_boxes, selectable_id, sizes_read_as_one, text_size_floor_px,
};
pub use construction_overlay::append_construction_overlay;
pub use email::{
    EmailAttachment, EmailCompileOptions, EmailOutput, PreloadedEmailAsset, compile_email_page,
    compile_email_page_with_lang,
};
pub use ir::{
    BlendMode, Color, FillRule, FilterSpec, FitMode, GradientPaint, GradientStop, ImageClip,
    LineCap, LineJoin, MaskShape, MaskSpec, Paint, Rect, Scene, SceneCommand, SceneGlyph,
    ShadowSpec, SrcRect, StrokeAlign, SvgStyle,
};
pub use layout::LayoutBox;
pub use text_morph::{TextMorphOp, TextMorphPlan, myers_lcs_pairs, plan_text_morph};
pub use text_outline::{
    OutlinedSceneGlyph, collect_text_outline_paths, outline_glyph_run_command,
    outline_glyph_run_commands, outline_glyphs_for_node, outline_source_glyph_run_commands,
};
