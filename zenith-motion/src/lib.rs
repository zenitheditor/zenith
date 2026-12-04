//! Deterministic motion timeline compilation, reverse-step evaluation,
//! cross-page `CompiledBox` Morph planning, and browser export IR for Zenith.
//!
//! Pure, C-free, wasm-safe, and `BTreeMap`-ordered. Depends only on
//! `zenith-core` and `zenith-geometry`.

mod camera;
mod eval;
mod export_ir;
mod extras;
mod morph;
mod paths;
mod pose;
mod timeline;

pub use camera::{CameraPose, CameraTarget, evaluate_camera, resolve_camera_targets};
pub use eval::{MotionQuery, NodeMotionState, evaluate_plan};
pub use export_ir::{
    ExportCameraKeyframe, ExportCue, ExportGeometryMorph, ExportMorphContour, ExportPose,
    ExportSpring, ExportTransition, SlideMotionExportIr, build_slide_export_ir,
    encode_camera_keyframe,
};
pub use extras::{
    CueExtras, FollowState, LineFocus, SeriesReveal, evaluate_extras, parse_line_set,
};
pub use morph::{BoxBounds, TransformMorphDelta, plan_transform_morph};
pub use paths::{collect_page_paths, page_path_geometry};
pub use timeline::{
    CompiledCameraKeyframe, CompiledCue, CompiledTransition, CuePose, CueTrigger, MotionPlan,
    ResolvedEasing, compile_page_motion,
};
