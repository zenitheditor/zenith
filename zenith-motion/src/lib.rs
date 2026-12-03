//! Deterministic motion timeline compilation, reverse-step evaluation,
//! cross-page `CompiledBox` Morph planning, and browser export IR for Zenith.
//!
//! Pure, C-free, wasm-safe, and `BTreeMap`-ordered. Depends only on
//! `zenith-core` and `zenith-geometry`.

mod camera;
mod eval;
mod export_ir;
mod morph;
mod pose;
mod timeline;

pub use camera::{CameraPose, CameraTarget, evaluate_camera, resolve_camera_targets};
pub use eval::{MotionQuery, NodeMotionState, evaluate_plan};
pub use export_ir::{
    ExportCameraKeyframe, ExportCue, ExportGeometryMorph, ExportMorphContour, ExportPose,
    ExportSpring, ExportTransition, SlideMotionExportIr, build_slide_export_ir,
    encode_camera_keyframe,
};
pub use morph::{BoxBounds, TransformMorphDelta, plan_transform_morph};
pub use timeline::{
    CompiledCameraKeyframe, CompiledCue, CompiledTransition, CueTrigger, MotionPlan,
    ResolvedEasing, compile_page_motion,
};
