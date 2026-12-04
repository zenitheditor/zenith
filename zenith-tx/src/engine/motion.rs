//! Atomic transaction handlers for page-level and node-level motion edits.

use zenith_core::{
    Diagnostic, Document, Duration, EasingLiteral, MotionCue, MotionDurationRef, MotionEasingRef,
    Node, NodeMotion, PageTransition,
};

use super::record_affected;

/// Parameters for [`apply_set_page_transition`].
#[derive(Debug, Clone, Copy)]
pub(super) struct PageTransitionInput<'a> {
    pub(super) page: &'a str,
    pub(super) kind: Option<&'a str>,
    pub(super) duration_ms: Option<f64>,
    pub(super) duration_token: Option<&'a str>,
    pub(super) easing: Option<&'a str>,
    pub(super) easing_token: Option<&'a str>,
}

/// Parameters for [`apply_set_node_motion`].
#[derive(Debug, Clone, Copy)]
pub(super) struct NodeMotionInput<'a> {
    pub(super) node: &'a str,
    pub(super) morph_key: Option<&'a str>,
    pub(super) stagger_ms: Option<f64>,
    pub(super) step: Option<u32>,
    pub(super) preset: Option<&'a str>,
    pub(super) trigger: Option<&'a str>,
    pub(super) delay_ms: Option<f64>,
    pub(super) duration_ms: Option<f64>,
    pub(super) duration_token: Option<&'a str>,
    pub(super) easing: Option<&'a str>,
    pub(super) easing_token: Option<&'a str>,
}

pub(super) fn apply_set_page_transition(
    input: PageTransitionInput<'_>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some(page) = doc.body.pages.iter_mut().find(|p| p.id == input.page) else {
        diagnostics.push(Diagnostic::error(
            "tx.unknown_page",
            format!(
                "set_page_transition: no page with id '{}' exists",
                input.page
            ),
            None,
            Some(input.page.to_owned()),
        ));
        return;
    };

    let Some(kind) = input.kind else {
        page.motion.transition = None;
        record_affected(input.page, affected);
        return;
    };

    let duration = build_duration_ref(input.duration_ms, input.duration_token);
    let easing = build_easing_ref(input.easing, input.easing_token);
    page.motion.transition = Some(PageTransition {
        kind: kind.to_owned(),
        duration,
        easing,
        source_span: None,
    });
    record_affected(input.page, affected);
}

pub(super) fn apply_set_page_notes(
    page_id: &str,
    notes: Option<&str>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some(page) = doc.body.pages.iter_mut().find(|p| p.id == page_id) else {
        diagnostics.push(Diagnostic::error(
            "tx.unknown_page",
            format!("set_page_notes: no page with id '{page_id}' exists"),
            None,
            Some(page_id.to_owned()),
        ));
        return;
    };
    page.motion.notes = notes.map(str::to_owned);
    record_affected(page_id, affected);
}

pub(super) fn apply_set_node_motion(
    input: NodeMotionInput<'_>,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some(page_idx) = find_node_page_index(doc, input.node) else {
        diagnostics.push(Diagnostic::error(
            "tx.unknown_node",
            format!("set_node_motion: no node with id '{}' exists", input.node),
            None,
            Some(input.node.to_owned()),
        ));
        return;
    };
    let Some(page) = doc.body.pages.get_mut(page_idx) else {
        return;
    };

    let entry = page
        .motion
        .nodes
        .entry(input.node.to_owned())
        .or_insert_with(NodeMotion::default);

    if let Some(key) = input.morph_key {
        entry.morph_key = if key.is_empty() {
            None
        } else {
            Some(key.to_owned())
        };
    }
    if let Some(ms) = input.stagger_ms {
        entry.stagger = if ms <= 0.0 {
            None
        } else {
            Some(MotionDurationRef::Literal(Duration::ms(ms)))
        };
    }
    if let Some(step) = input.step {
        let patch_cue = |target: &mut MotionCue| {
            target.step = step;
            if let Some(tr) = input.trigger {
                target.trigger = Some(tr.to_owned());
            }
            if let Some(pr) = input.preset {
                target.preset = Some(pr.to_owned());
            }
            if let Some(ms) = input.delay_ms {
                target.delay = Some(MotionDurationRef::Literal(Duration::ms(ms)));
            }
            if let Some(dur) = build_duration_ref(input.duration_ms, input.duration_token) {
                target.duration = Some(dur);
            }
            if let Some(ea) = build_easing_ref(input.easing, input.easing_token) {
                target.easing = Some(ea);
            }
            target.source_span = None;
        };

        if let Some(existing) = entry.cues.iter_mut().find(|c| c.step == step) {
            patch_cue(existing);
        } else if entry.cues.len() == 1
            && let Some(only) = entry.cues.first_mut()
        {
            // Moving a single-cue node to a new step updates in-place instead
            // of silently accumulating duplicate cues.
            patch_cue(only);
        } else {
            let mut cue = MotionCue {
                step,
                trigger: None,
                preset: None,
                delay: None,
                duration: None,
                easing: None,
                tx: None,
                ty: None,
                scale: None,
                rotate: None,
                opacity: None,
                follow: None,
                auto_orient: None,
                lines: None,
                series: None,
                stray_entries: Vec::new(),
                source_span: None,
            };
            patch_cue(&mut cue);
            entry.cues.push(cue);
            entry.cues.sort_by_key(|c| c.step);
        }
    }

    if entry.is_empty() {
        page.motion.nodes.remove(input.node);
    }
    record_affected(input.node, affected);
}

pub(super) fn apply_clear_node_motion(
    node_id: &str,
    doc: &mut Document,
    diagnostics: &mut Vec<Diagnostic>,
    affected: &mut Vec<String>,
) {
    let Some(page_idx) = find_node_page_index(doc, node_id) else {
        diagnostics.push(Diagnostic::error(
            "tx.unknown_node",
            format!("clear_node_motion: no node with id '{node_id}' exists"),
            None,
            Some(node_id.to_owned()),
        ));
        return;
    };
    if let Some(page) = doc.body.pages.get_mut(page_idx) {
        page.motion.nodes.remove(node_id);
        record_affected(node_id, affected);
    }
}

fn build_duration_ref(ms: Option<f64>, token: Option<&str>) -> Option<MotionDurationRef> {
    if let Some(tok) = token {
        Some(MotionDurationRef::Token(tok.to_owned()))
    } else {
        ms.map(|v| MotionDurationRef::Literal(Duration::ms(v)))
    }
}

fn build_easing_ref(named: Option<&str>, token: Option<&str>) -> Option<MotionEasingRef> {
    if let Some(tok) = token {
        Some(MotionEasingRef::Token(tok.to_owned()))
    } else {
        named.map(|s| {
            let lit = if s == "linear" {
                EasingLiteral::Linear
            } else {
                EasingLiteral::Named(s.to_owned())
            };
            MotionEasingRef::Literal(lit)
        })
    }
}

fn find_node_page_index(doc: &Document, node_id: &str) -> Option<usize> {
    doc.body
        .pages
        .iter()
        .position(|p| contains_node(&p.children, node_id))
}

fn contains_node(nodes: &[Node], target: &str) -> bool {
    for node in nodes {
        if node.id() == Some(target) {
            return true;
        }
        if let Some(children) = node.children()
            && contains_node(children, target)
        {
            return true;
        }
    }
    false
}
