//! Serializable export IR consumed by `zenith-render/src/html/` (passed as
//! pre-serialized JSON from `zenith-pipeline` so `zenith-render` stays `serde`-free).

use serde::Serialize;
use zenith_geometry::{MorphContourBuffer, bake_css_linear, eval_spring, format_css_linear};

use crate::morph::TransformMorphDelta;
use crate::timeline::{
    CompiledCameraKeyframe, CompiledCue, CuePose, CueTrigger, MotionPlan, ResolvedEasing,
};

/// Raw analytical spring parameters exported for the ~350-byte JS mid-flight
/// click interruption solver in `zenith-render/src/html/runtime.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ExportSpring {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
    pub velocity: f64,
}

/// Serialized transition metadata for one slide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportTransition {
    pub kind: String,
    pub duration_ms: f64,
    pub css_easing: String,
    pub fallback_easing: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spring: Option<ExportSpring>,
}

/// Serialized cue pose.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ExportPose {
    pub tx: f64,
    pub ty: f64,
    pub scale: f64,
    pub rotate_deg: f64,
    pub opacity: f64,
}

impl From<CuePose> for ExportPose {
    fn from(p: CuePose) -> Self {
        Self {
            tx: p.tx,
            ty: p.ty,
            scale: p.scale,
            rotate_deg: p.rotate_deg,
            opacity: p.opacity,
        }
    }
}

/// Serialized click-step cue with Rust-baked CSS `linear(...)` spring easing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportCue {
    pub node_id: String,
    pub step: u32,
    pub trigger: &'static str,
    pub delay_ms: f64,
    pub duration_ms: f64,
    pub css_easing: String,
    pub fallback_easing: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spring: Option<ExportSpring>,
    pub from: ExportPose,
    pub to: ExportPose,
    pub is_entrance: bool,
    pub is_exit: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub draw: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub write: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    /// Sampled `[x, y, angle_deg]` motion path waypoints for `Follow` cues.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub follow_samples: Vec<[f32; 3]>,
}

/// Serialized page-level camera keyframe in viewBox coordinates.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportCameraKeyframe {
    pub step: u32,
    pub tx: f64,
    pub ty: f64,
    pub zoom: f64,
    pub duration_ms: f64,
    pub css_easing: String,
    pub fallback_easing: String,
}

/// Compact `Float32Array`-ready Procrustes morph contour for HTML `rAF` playback.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportMorphContour {
    pub closed: bool,
    pub centroid_from: [f32; 2],
    pub centroid_to: [f32; 2],
    pub rotation_rad: f32,
    pub scale_from: f32,
    pub scale_to: f32,
    pub from_local: Vec<f32>,
    pub to_local_aligned: Vec<f32>,
}

impl From<MorphContourBuffer> for ExportMorphContour {
    fn from(b: MorphContourBuffer) -> Self {
        Self {
            closed: b.closed,
            centroid_from: b.centroid_from,
            centroid_to: b.centroid_to,
            rotation_rad: b.rotation_rad,
            scale_from: b.scale_from,
            scale_to: b.scale_to,
            from_local: b.from_local,
            to_local_aligned: b.to_local_aligned,
        }
    }
}

/// Serialized cross-page `GeometryMorph` payload driven by the HTML `rAF` loop.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExportGeometryMorph {
    pub morph_key: String,
    pub from_node_id: String,
    pub to_node_id: String,
    pub duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spring: Option<ExportSpring>,
    pub contours: Vec<ExportMorphContour>,
}

/// Complete motion payload embedded per slide inside `deck.html`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlideMotionExportIr {
    pub max_step: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<ExportTransition>,
    pub cues: Vec<ExportCue>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub morphs: Vec<TransformMorphDelta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub geometry_morphs: Vec<ExportGeometryMorph>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cameras: Vec<ExportCameraKeyframe>,
}

impl SlideMotionExportIr {
    /// Attach resolved camera keyframes to this slide's export IR.
    #[must_use]
    pub fn with_cameras(mut self, cameras: Vec<ExportCameraKeyframe>) -> Self {
        self.cameras = cameras;
        self
    }

    /// Attach pre-normalized `GeometryMorph` buffers to this slide's export IR.
    #[must_use]
    pub fn with_geometry_morphs(mut self, geometry_morphs: Vec<ExportGeometryMorph>) -> Self {
        self.geometry_morphs = geometry_morphs;
        self
    }
}

/// Encode a [`CompiledCameraKeyframe`] with resolved `(tx, ty, zoom)` viewBox
/// transform coordinates.
#[must_use]
pub fn encode_camera_keyframe(
    cam: &CompiledCameraKeyframe,
    tx: f64,
    ty: f64,
    zoom: f64,
) -> ExportCameraKeyframe {
    let (css_easing, fallback_easing, _) = encode_easing(cam.easing, cam.duration_ms);
    ExportCameraKeyframe {
        step: cam.step,
        tx,
        ty,
        zoom,
        duration_ms: cam.duration_ms,
        css_easing,
        fallback_easing,
    }
}

/// Bake a [`MotionPlan`] and cross-page [`TransformMorphDelta`]s into a
/// deterministic [`SlideMotionExportIr`].
#[must_use]
pub fn build_slide_export_ir(
    plan: &MotionPlan,
    morphs: Vec<TransformMorphDelta>,
) -> SlideMotionExportIr {
    let transition = plan.transition.as_ref().map(|tr| {
        let (css_easing, fallback_easing, spring) = encode_easing(tr.easing, tr.duration_ms);
        ExportTransition {
            kind: tr.kind.clone(),
            duration_ms: tr.duration_ms,
            css_easing,
            fallback_easing,
            spring,
        }
    });

    let mut cues = Vec::new();
    for step_cues in plan.steps.values() {
        for cue in step_cues {
            cues.push(encode_cue(cue));
        }
    }

    let cameras = plan
        .cameras
        .iter()
        .map(|cam| encode_camera_keyframe(cam, cam.pan_x, cam.pan_y, cam.zoom))
        .collect();

    SlideMotionExportIr {
        max_step: plan.max_step,
        transition,
        cues,
        morphs,
        geometry_morphs: Vec::new(),
        cameras,
    }
}

fn encode_cue(cue: &CompiledCue) -> ExportCue {
    let (css_easing, fallback_easing, spring) = encode_easing(cue.easing, cue.duration_ms);
    let trigger = match cue.trigger {
        CueTrigger::OnClick => "on-click",
        CueTrigger::WithPrev => "with-prev",
        CueTrigger::AfterPrev => "after-prev",
    };
    ExportCue {
        node_id: cue.node_id.clone(),
        step: cue.step,
        trigger,
        delay_ms: cue.delay_ms,
        duration_ms: cue.duration_ms,
        css_easing,
        fallback_easing,
        spring,
        from: cue.from.into(),
        to: cue.to.into(),
        is_entrance: cue.is_entrance,
        is_exit: cue.is_exit,
        draw: cue.draw,
        write: cue.write,
        lines: cue.lines.clone(),
        series: cue.series.clone(),
        follow_samples: Vec::new(),
    }
}

fn encode_easing(
    easing: ResolvedEasing,
    duration_ms: f64,
) -> (String, String, Option<ExportSpring>) {
    match easing {
        ResolvedEasing::Linear => ("linear".to_owned(), "linear".to_owned(), None),
        ResolvedEasing::CubicBezier(cb) => {
            let s = format!("cubic-bezier({},{},{},{})", cb.x1, cb.y1, cb.x2, cb.y2);
            (s.clone(), s, None)
        }
        ResolvedEasing::Spring(params) => {
            let t_sec = duration_ms.max(1.0) / 1000.0;
            let baked = bake_css_linear(|t| eval_spring(params, t * t_sec).unwrap_or(t), 5e-4, 96)
                .map(|pts| format_css_linear(&pts))
                .unwrap_or_else(|_| "cubic-bezier(0.22,1,0.36,1)".to_owned());
            (
                baked,
                "cubic-bezier(0.22,1,0.36,1)".to_owned(),
                Some(ExportSpring {
                    stiffness: params.stiffness,
                    damping: params.damping,
                    mass: params.mass,
                    velocity: params.velocity,
                }),
            )
        }
        ResolvedEasing::Steps { count, jump_end } => {
            let pos = if jump_end { "end" } else { "start" };
            let s = format!("steps({count},{pos})");
            (s.clone(), s, None)
        }
    }
}
