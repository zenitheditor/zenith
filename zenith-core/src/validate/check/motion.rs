//! Motion correctness and AI choreography hygiene validation pass (`motion.*`).

use std::collections::{BTreeMap, BTreeSet};

use zenith_geometry::SpringParams;

use crate::ast::document::Document;
use crate::ast::motion::{
    CUE_PRESETS, CUE_TRIGGERS, Duration, EasingLiteral, MotionDurationRef, MotionEasingRef,
    NAMED_EASINGS, TRANSITION_KINDS,
};
use crate::diagnostics::Diagnostic;
use crate::tokens::{ResolvedToken, ResolvedValue};

const MAX_RECOMMENDED_STEPS_PER_PAGE: usize = 8;
const MAX_RECOMMENDED_BUILD_DURATION_MS: f64 = 1500.0;
const MIN_RECOMMENDED_SPRING_ZETA: f64 = 0.35;

/// Validate all page-level and node-level motion declarations across `doc`.
pub(super) fn check_motion(
    doc: &Document,
    resolved: &BTreeMap<String, ResolvedToken>,
    referenced_token_ids: &mut BTreeSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    // Collect morph keys per page to detect duplicates on the same page and
    // unmatched morph keys across adjacent pages.
    let mut page_morph_keys: Vec<BTreeSet<String>> = Vec::with_capacity(doc.body.pages.len());

    for page in &doc.body.pages {
        let mut keys_on_page = BTreeSet::new();
        let mut steps_on_page = BTreeSet::new();
        let mut ids_on_page = BTreeSet::new();
        super::passes::collect_local_ids(&page.children, &mut ids_on_page);
        let mut paths_on_page = BTreeSet::new();
        collect_path_ids(&page.children, &mut paths_on_page);

        if let Some(dur) = &page.motion.auto_advance {
            check_duration_literal(dur, &page.id, "auto-advance", page.source_span, diagnostics);
        }
        if let Some(tr) = &page.motion.transition {
            check_keyword(
                Keyword {
                    field: "transition kind",
                    value: &tr.kind,
                    allowed: TRANSITION_KINDS,
                },
                &page.id,
                tr.source_span,
                diagnostics,
            );
            if let Some(dur) = &tr.duration {
                if let MotionDurationRef::Token(id) = dur {
                    referenced_token_ids.insert(id.clone());
                }
                check_duration_ref(dur, &page.id, resolved, tr.source_span, diagnostics);
            }
            if let Some(easing) = &tr.easing {
                if let MotionEasingRef::Token(id) = easing {
                    referenced_token_ids.insert(id.clone());
                }
                check_easing_ref(easing, &page.id, resolved, tr.source_span, diagnostics);
            }
        }
        if let Some(defaults) = &page.motion.defaults {
            if let Some(enter) = &defaults.enter {
                check_keyword(
                    Keyword {
                        field: "motion-defaults enter",
                        value: enter,
                        allowed: CUE_PRESETS,
                    },
                    &page.id,
                    defaults.source_span,
                    diagnostics,
                );
            }
            if let Some(dur) = &defaults.duration {
                if let MotionDurationRef::Token(id) = dur {
                    referenced_token_ids.insert(id.clone());
                }
                check_duration_ref(dur, &page.id, resolved, defaults.source_span, diagnostics);
            }
            if let Some(easing) = &defaults.easing {
                if let MotionEasingRef::Token(id) = easing {
                    referenced_token_ids.insert(id.clone());
                }
                check_easing_ref(
                    easing,
                    &page.id,
                    resolved,
                    defaults.source_span,
                    diagnostics,
                );
            }
        }

        for hold in &page.motion.holds {
            match &hold.duration {
                Some(dur) => {
                    check_duration_literal(dur, &page.id, "hold", hold.source_span, diagnostics);
                }
                None => diagnostics.push(Diagnostic::error(
                    "motion.invalid_hold",
                    format!(
                        "page '{}' hold step={} needs `duration=(ms)N` or `duration=(s)N`",
                        page.id, hold.step
                    ),
                    hold.source_span,
                    Some(page.id.clone()),
                )),
            }
        }
        for cam in &page.motion.camera {
            if cam.step > 0 {
                steps_on_page.insert(cam.step);
            }
            if let Some(z) = cam.zoom
                && (!z.is_finite() || z <= 0.0)
            {
                diagnostics.push(Diagnostic::error(
                    "motion.invalid_camera_zoom",
                    format!(
                        "page '{}' camera keyframe at step {} has non-positive zoom {}",
                        page.id, cam.step, z
                    ),
                    cam.source_span,
                    Some(page.id.clone()),
                ));
            }
            if let Some(focus) = &cam.focus {
                check_target(
                    Target {
                        field: "camera focus",
                        node: focus,
                    },
                    &ids_on_page,
                    &page.id,
                    cam.source_span,
                    diagnostics,
                );
            }
            if let Some(dur) = &cam.duration {
                if let MotionDurationRef::Token(id) = dur {
                    referenced_token_ids.insert(id.clone());
                }
                check_duration_ref(dur, &page.id, resolved, cam.source_span, diagnostics);
            }
            if let Some(easing) = &cam.easing {
                if let MotionEasingRef::Token(id) = easing {
                    referenced_token_ids.insert(id.clone());
                }
                check_easing_ref(easing, &page.id, resolved, cam.source_span, diagnostics);
            }
        }

        for (node_id, node_motion) in &page.motion.nodes {
            if let Some(key) = &node_motion.morph_key
                && !keys_on_page.insert(key.clone())
            {
                diagnostics.push(Diagnostic::error(
                    "motion.duplicate_morph_key",
                    format!(
                        "page '{}' declares duplicate morph-key '{}' on node '{}'",
                        page.id, key, node_id
                    ),
                    node_motion.source_span,
                    Some(node_id.clone()),
                ));
            }
            if let Some(stagger) = &node_motion.stagger {
                if let MotionDurationRef::Token(id) = stagger {
                    referenced_token_ids.insert(id.clone());
                }
                check_duration_ref(
                    stagger,
                    node_id,
                    resolved,
                    node_motion.source_span,
                    diagnostics,
                );
            }
            for cue in &node_motion.cues {
                if !cue.stray_entries.is_empty() {
                    diagnostics.push(Diagnostic::error(
                        "motion.invalid_cue_entry",
                        format!(
                            "node '{node_id}' has a cue with {}. Put each cue on its own line and use only cue properties.",
                            cue.stray_entries.join(", ")
                        ),
                        cue.source_span,
                        Some(node_id.clone()),
                    ));
                }
                if cue.step == 0 {
                    diagnostics.push(Diagnostic::error(
                        "motion.invalid_step_order",
                        format!(
                            "node '{}' has cue step=0; build steps must be >= 1",
                            node_id
                        ),
                        cue.source_span,
                        Some(node_id.clone()),
                    ));
                } else {
                    steps_on_page.insert(cue.step);
                }
                if let Some(preset) = &cue.preset {
                    check_keyword(
                        Keyword {
                            field: "cue preset",
                            value: preset,
                            allowed: CUE_PRESETS,
                        },
                        node_id,
                        cue.source_span,
                        diagnostics,
                    );
                }
                if let Some(trigger) = &cue.trigger {
                    check_keyword(
                        Keyword {
                            field: "cue trigger",
                            value: trigger,
                            allowed: CUE_TRIGGERS,
                        },
                        node_id,
                        cue.source_span,
                        diagnostics,
                    );
                }
                if let Some(follow) = &cue.follow {
                    check_target(
                        Target {
                            field: "cue follow",
                            node: follow,
                        },
                        &paths_on_page,
                        node_id,
                        cue.source_span,
                        diagnostics,
                    );
                }
                if let Some(delay) = &cue.delay {
                    if let MotionDurationRef::Token(id) = delay {
                        referenced_token_ids.insert(id.clone());
                    }
                    check_duration_ref(delay, node_id, resolved, cue.source_span, diagnostics);
                }
                if let Some(dur) = &cue.duration {
                    if let MotionDurationRef::Token(id) = dur {
                        referenced_token_ids.insert(id.clone());
                    }
                    check_duration_ref(dur, node_id, resolved, cue.source_span, diagnostics);
                }
                if let Some(easing) = &cue.easing {
                    if let MotionEasingRef::Token(id) = easing {
                        referenced_token_ids.insert(id.clone());
                    }
                    check_easing_ref(easing, node_id, resolved, cue.source_span, diagnostics);
                }
            }
        }

        if steps_on_page.len() > MAX_RECOMMENDED_STEPS_PER_PAGE {
            diagnostics.push(Diagnostic::warning(
                "motion.too_many_steps",
                format!(
                    "page '{}' has {} distinct animation steps (recommended <= {})",
                    page.id,
                    steps_on_page.len(),
                    MAX_RECOMMENDED_STEPS_PER_PAGE
                ),
                page.source_span,
                Some(page.id.clone()),
            ));
        }

        page_morph_keys.push(keys_on_page);
    }

    // Warn when an explicit morph-key appears on only one page in the document.
    for (idx, keys) in page_morph_keys.iter().enumerate() {
        let Some(page) = doc.body.pages.get(idx) else {
            continue;
        };
        for key in keys {
            let matched_elsewhere = page_morph_keys
                .iter()
                .enumerate()
                .any(|(other_idx, other)| other_idx != idx && other.contains(key));
            if !matched_elsewhere {
                diagnostics.push(Diagnostic::warning(
                    "motion.unmatched_morph_key",
                    format!(
                        "page '{}' declares morph-key '{}' with no matching node on any other page",
                        page.id, key
                    ),
                    page.source_span,
                    Some(page.id.clone()),
                ));
            }
        }
    }
}

/// A keyword-valued motion field and the vocabulary it must come from.
#[derive(Clone, Copy)]
struct Keyword<'a> {
    field: &'a str,
    value: &'a str,
    allowed: &'a [&'a str],
}

/// Warn when a motion keyword is outside its vocabulary. The engine falls back
/// silently at render time, so the typo is otherwise invisible.
fn check_keyword(
    keyword: Keyword<'_>,
    subject: &str,
    span: Option<crate::ast::Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if keyword.allowed.contains(&keyword.value) {
        return;
    }
    diagnostics.push(Diagnostic::warning(
        "motion.unknown_keyword",
        format!(
            "{subject} {} '{}' is not recognized; use one of: {}",
            keyword.field,
            keyword.value,
            keyword.allowed.join(", ")
        ),
        span,
        Some(subject.to_owned()),
    ));
}

/// A motion field that names another node on the same page.
#[derive(Clone, Copy)]
struct Target<'a> {
    field: &'a str,
    node: &'a str,
}

/// Collect the ids of every `path` node in `children`, descending into containers.
fn collect_path_ids(children: &[crate::ast::node::Node], out: &mut BTreeSet<String>) {
    for child in children {
        if let crate::ast::node::Node::Path(path) = child {
            out.insert(path.id.clone());
        }
        if let Some(grandchildren) = child.children() {
            collect_path_ids(grandchildren, out);
        }
    }
}

/// Error when `camera focus` names a node absent from the page, or `cue follow`
/// names no `path` node on the page.
fn check_target(
    target: Target<'_>,
    ids_on_page: &BTreeSet<String>,
    subject: &str,
    span: Option<crate::ast::Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if ids_on_page.contains(target.node) {
        return;
    }
    diagnostics.push(Diagnostic::error(
        "motion.unknown_target",
        format!(
            "{subject} {} references '{}', which is not a matching node on this page",
            target.field, target.node
        ),
        span,
        Some(subject.to_owned()),
    ));
}

fn check_duration_literal(
    dur: &Duration,
    subject: &str,
    label: &str,
    span: Option<crate::ast::Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(ms) = dur.to_ms() else {
        diagnostics.push(Diagnostic::error(
            "motion.negative_duration",
            format!(
                "{subject} {label} has unsupported or non-finite duration '{}'",
                dur.to_kdl_string()
            ),
            span,
            Some(subject.to_owned()),
        ));
        return;
    };
    if ms < 0.0 {
        diagnostics.push(Diagnostic::error(
            "motion.negative_duration",
            format!("{subject} {label} duration must be >= 0ms, got {ms}ms"),
            span,
            Some(subject.to_owned()),
        ));
    } else if label != "auto-advance" && label != "hold" && ms > MAX_RECOMMENDED_BUILD_DURATION_MS {
        diagnostics.push(Diagnostic::warning(
            "motion.excessive_duration",
            format!(
                "{subject} {label} duration {ms}ms exceeds recommended slide build ceiling ({MAX_RECOMMENDED_BUILD_DURATION_MS}ms)"
            ),
            span,
            Some(subject.to_owned()),
        ));
    }
}

fn check_duration_ref(
    dur_ref: &MotionDurationRef,
    subject: &str,
    resolved: &BTreeMap<String, ResolvedToken>,
    span: Option<crate::ast::Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match dur_ref {
        MotionDurationRef::Literal(dur) => {
            check_duration_literal(dur, subject, "cue", span, diagnostics);
        }
        MotionDurationRef::Token(id) => match resolved.get(id.as_str()).map(|t| &t.value) {
            Some(ResolvedValue::Duration(dur)) => {
                check_duration_literal(dur, subject, "cue", span, diagnostics);
            }
            Some(
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Dimension(_)
                | ResolvedValue::Number(_)
                | ResolvedValue::FontFamily(_)
                | ResolvedValue::FontWeight(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Easing(_),
            )
            | None => {
                diagnostics.push(Diagnostic::error(
                    "motion.unknown_duration_token",
                    format!("{subject} references unknown or non-duration token '{id}'"),
                    span,
                    Some(subject.to_owned()),
                ));
            }
        },
    }
}

fn check_easing_ref(
    easing_ref: &MotionEasingRef,
    subject: &str,
    resolved: &BTreeMap<String, ResolvedToken>,
    span: Option<crate::ast::Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match easing_ref {
        MotionEasingRef::Literal(lit) => check_easing_literal(lit, subject, span, diagnostics),
        MotionEasingRef::Token(id) => match resolved.get(id.as_str()).map(|t| &t.value) {
            Some(ResolvedValue::Easing(lit)) => {
                check_easing_literal(lit, subject, span, diagnostics);
            }
            Some(
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Dimension(_)
                | ResolvedValue::Number(_)
                | ResolvedValue::FontFamily(_)
                | ResolvedValue::FontWeight(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Duration(_),
            )
            | None => {
                diagnostics.push(Diagnostic::error(
                    "motion.unknown_easing_token",
                    format!("{subject} references unknown or non-easing token '{id}'"),
                    span,
                    Some(subject.to_owned()),
                ));
            }
        },
    }
}

fn check_easing_literal(
    lit: &EasingLiteral,
    subject: &str,
    span: Option<crate::ast::Span>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if let EasingLiteral::Named(name) = lit {
        check_keyword(
            Keyword {
                field: "easing",
                value: name,
                allowed: NAMED_EASINGS,
            },
            subject,
            span,
            diagnostics,
        );
    }
    if let EasingLiteral::Spring {
        stiffness,
        damping,
        mass,
        velocity,
    } = lit
    {
        let params = SpringParams {
            stiffness: *stiffness,
            damping: *damping,
            mass: *mass,
            velocity: *velocity,
        };
        if let Ok(zeta) = params.damping_ratio() {
            if zeta < MIN_RECOMMENDED_SPRING_ZETA {
                diagnostics.push(Diagnostic::warning(
                    "motion.high_overshoot_spring",
                    format!(
                        "{subject} uses a low-damping spring (zeta={zeta:.2} < {MIN_RECOMMENDED_SPRING_ZETA}); consider higher damping for slides"
                    ),
                    span,
                    Some(subject.to_owned()),
                ));
            }
        } else {
            diagnostics.push(Diagnostic::error(
                "motion.invalid_spring_params",
                format!(
                    "{subject} spring requires finite positive stiffness, damping, and mass (damping == 0 never settles)"
                ),
                span,
                Some(subject.to_owned()),
            ));
        }
    }
}
