//! Agent-facing descriptor for the motion grammar (`zenith schema motion`).
//!
//! Vocabulary rows pair each keyword from [`crate::ast::motion`] with its
//! effect. A test keeps every row in step with the shared constants.

use crate::ast::motion::{CUE_PRESETS, CUE_TRIGGERS, NAMED_EASINGS, TRANSITION_KINDS};

/// One named field or keyword with its meaning.
pub type MotionRow = (&'static str, &'static str);

/// Static description of the `.zen` motion grammar and its export support.
#[derive(Debug, Clone, Copy)]
pub struct MotionDescriptor {
    pub summary: &'static str,
    pub step_model: &'static str,
    pub page_attributes: &'static [MotionRow],
    pub page_children: &'static [MotionRow],
    pub node_block: &'static str,
    pub cue_attributes: &'static [MotionRow],
    pub presets: &'static [MotionRow],
    pub triggers: &'static [MotionRow],
    pub transitions: &'static [MotionRow],
    pub named_easings: &'static [MotionRow],
    pub export_support: &'static [MotionRow],
    pub example: &'static str,
}

const PRESETS: &[MotionRow] = &[
    ("fade", "entrance: opacity 0 to 1"),
    ("fade-up", "entrance: fade in while rising 28 px"),
    ("fade-down", "entrance: fade in while dropping 28 px"),
    ("fade-left", "entrance: fade in while moving 36 px left"),
    ("fade-right", "entrance: fade in while moving 36 px right"),
    ("scale-in", "entrance: fade in from 88% scale"),
    (
        "pop",
        "entrance: fade in from 72% scale; pair with a spring easing",
    ),
    ("draw", "entrance: stroke draws on along the path"),
    ("write", "entrance: text or stroke writes on"),
    ("fade-out", "exit: opacity 1 to 0"),
    ("scale-out", "exit: fade out to 88% scale"),
    ("pulse", "emphasis: scale to 106% and settle"),
    (
        "move",
        "no entrance: from the current pose to the cue's tx/ty/scale/rotate/opacity; the node stays visible at step 0",
    ),
];

const TRIGGERS: &[MotionRow] = &[
    (
        "on-click",
        "default: the cue starts when its step starts, plus `delay`",
    ),
    (
        "with-prev",
        "starts with the step, like on-click; marks intent for editors",
    ),
    (
        "after-prev",
        "starts when every earlier cue in the same step has ended, plus `delay`",
    ),
];

const TRANSITIONS: &[MotionRow] = &[
    ("cut", "no animation between pages"),
    ("fade", "default: cross-fade from the previous page"),
    ("slide", "the new page pushes the previous page out"),
    (
        "morph",
        "nodes with the same `morph-key` (else the same id) on both pages animate position and size; `path` nodes with the same key morph shape",
    ),
];

const NAMED_EASINGS_ROWS: &[MotionRow] = &[
    ("linear", "constant speed"),
    ("ease", "CSS ease"),
    ("ease-in", "CSS ease-in"),
    ("ease-out", "default: fast start, soft landing"),
    ("ease-in-out", "CSS ease-in-out"),
    ("snappy", "spring 320/28/1, quick and settled"),
    ("gentle", "spring 170/24/1, slow and smooth"),
    ("bouncy", "spring 300/16/1, visible overshoot"),
];

/// The motion grammar descriptor.
#[must_use]
pub fn motion_descriptor() -> MotionDescriptor {
    MotionDescriptor {
        summary: "Plain-text motion for slides, decks, and videos: page transitions, numbered build \
            steps of node cues, cross-page morphs, camera moves, and speaker notes. Every motion \
            renders deterministically to an HTML presenter, PNG frames, MP4, or a PDF with one page \
            per step.",
        step_model: "Step 0 is the page as it first appears. Nodes with an entrance cue are hidden \
            at step 0. Each cue names a `step` >= 1; all cues with the same step play together. \
            The HTML presenter advances one step per click or arrow key. Frame and MP4 export play \
            every step in order: each step lasts the page `auto-advance` (inherited from the first \
            page), else its longest cue plus 0.6 s. A step whose cues or camera move run longer \
            than `auto-advance` lasts that motion plus 1/60 s. Clip length is the same at any \
            `fps` to within one frame. The next page then enters through its \
            `transition`. A cue without `duration` uses `motion-defaults duration`, else the spring \
            settle time, else 320 ms. A cue without `easing` uses `motion-defaults easing`, else \
            `ease-out`. Pose fields are end values relative to the authored place; a field a cue \
            leaves out keeps its value from the node's earlier cues. Scale and rotation pivot on the \
            node's center. Durations and easings accept literals or `(token)\"id\"` refs to `duration` \
            and `easing` tokens (`zenith schema token easing`). For video, `motion.too_many_steps` and \
            `motion.excessive_duration` are slide pacing advice; a root `diagnostics { allow \"motion.too_many_steps\" }` \
            block silences them.",
        page_attributes: &[
            (
                "auto-advance",
                "duration — time from the start of each step to the next step or page, at least \
                 the step's longest motion plus 1/60 s. Pages without it inherit the first \
                 page value. Drives HTML autoplay and frame/MP4 pacing. \
                 A `hold` child overrides it per step",
            ),
            (
                "fps",
                "integer — frame rate for frame/MP4 export when `--fps` is absent. Read from the \
                 first page only. Default 30",
            ),
            (
                "loop",
                "bool — HTML presenter wraps from the last page to the first. Read from the first page",
            ),
        ],
        page_children: &[
            (
                "transition",
                "`transition kind=\"morph\" duration=(ms)500 easing=\"snappy\"` — how this page enters \
                 from the previous page. A bare string works too: `transition \"fade\"`",
            ),
            (
                "notes",
                "`notes \"text\"` — speaker notes. Shown in the HTML presenter notes drawer only",
            ),
            (
                "motion-defaults",
                "`motion-defaults enter=\"fade-up\" duration=(ms)400 easing=\"snappy\"` — preset, \
                 duration, and easing for cues on this page that omit them",
            ),
            (
                "camera",
                "`camera step=2 focus=\"node.id\" zoom=1.4 pan-x=0 pan-y=0 duration=(ms)600 \
                 easing=\"gentle\"` — page pan and zoom at a step. `focus` centers a node on this \
                 page as far as the view stays inside the page. Repeat for more keyframes",
            ),
            (
                "hold",
                "`hold step=2 duration=(s)1.5` — in frame and MP4 export, step 2 holds this long after \
                 its motion settles. Overrides `auto-advance` for that step. Step 0 and the last step \
                 count. Repeat per step",
            ),
        ],
        node_block: "motion morph-key=\"<key>\" stagger=(ms)80 {\n\
            \x20 cue step=1 preset=\"fade-up\" duration=(ms)400 easing=\"snappy\"\n\
            \x20 cue step=3 preset=\"fade-out\"\n\
            }\n\
            \n\
            Place `motion` as a child of any node that has an `id`. `morph-key` pairs this node \
            with a node on another page for a `morph` transition; keys must be unique per page. \
            `stagger` on a `group` or `frame` applies each cue to every direct child, each one \
            `stagger` later than the one before. A `motion` with only `morph-key` and no cues is \
            valid.",
        cue_attributes: &[
            ("step", "integer >= 1 — the build step this cue plays in"),
            ("preset", "keyword — the motion; see Presets"),
            ("trigger", "keyword — see Triggers"),
            ("delay", "duration — wait after the cue's start"),
            ("duration", "duration — how long the motion runs"),
            ("easing", "named easing or `(token)\"id\"`"),
            (
                "tx / ty",
                "px number — end offset from the authored place. A cue with a pose field and no \
                 preset is a `move`",
            ),
            (
                "scale",
                "number — end scale (1 = authored size), around the node's center",
            ),
            ("rotate", "degrees — end rotation, around the node's center"),
            ("opacity", "0..1 — end opacity"),
            (
                "follow",
                "`path` node id — the node travels along that path on the same page",
            ),
            ("auto-orient", "bool — rotate along the `follow` path"),
            (
                "lines",
                "`\"2-4,7\"` — on a `code` node, highlight these lines and dim the rest. The focus \
                 cross-fades from the previous focus over the cue's `duration` and `easing`",
            ),
            (
                "series",
                "`\"0\"`, `\"all\"`, or a series label — on a `chart` node, the series stays hidden \
                 until this cue's step, then fades in over the cue's `duration` and `easing`",
            ),
        ],
        presets: PRESETS,
        triggers: TRIGGERS,
        transitions: TRANSITIONS,
        named_easings: NAMED_EASINGS_ROWS,
        export_support: &[
            (
                "--html OUT",
                "every feature: presets, transitions, morph, camera, draw/write, follow, lines, \
                 series, notes, autoplay, loop",
            ),
            (
                "--frames DIR / --video OUT.mp4|.mkv [--codec h264|av1|hevc] [--cq N]",
                "every feature the HTML presenter has except notes, autoplay, and loop. `--frames` writes `manifest.json` with a `timeline` of every step start and `events`: every cue, camera move, and page transition, with its `kind`, node, start, \
                 arrive, and end seconds, page box, and from/to pose. `arrive_sec` is when the motion \
                 first comes within 2% of its target: a spring arrives well before it ends. Gradients dither against banding. Video encodes in-process: H.264 (default, quality 18) or AV1 on the CPU, or NVENC in an `nvenc` build. No ffmpeg",
            ),
            (
                "--pdf OUT --expand-steps",
                "one vector page per settled step, for handouts",
            ),
            (
                "--png / --svg / --pdf",
                "every node at its authored place, with no motion applied (exit cues stay visible)",
            ),
        ],
        example: concat!(
            "page id=\"intro\" w=(px)1920 h=(px)1080 auto-advance=(s)2.5 fps=30 {\n",
            "  notes \"Open on the title, then reveal the card.\"\n",
            "  motion-defaults duration=(ms)450 easing=\"snappy\"\n",
            "  text id=\"title\" x=(px)160 y=(px)140 w=(px)1600 h=(px)120 { span \"Hello\"\n",
            "    motion { cue step=1 preset=\"fade-up\" }\n",
            "  }\n",
            "  rect id=\"card\" x=(px)160 y=(px)360 w=(px)640 h=(px)360 {\n",
            "    motion morph-key=\"hero\" { cue step=2 preset=\"pop\" }\n",
            "  }\n",
            "}\n",
            "page id=\"detail\" w=(px)1920 h=(px)1080 {\n",
            "  transition kind=\"morph\" duration=(ms)600 easing=\"gentle\"\n",
            "  rect id=\"card.big\" x=(px)0 y=(px)0 w=(px)1920 h=(px)1080 {\n",
            "    motion morph-key=\"hero\"\n",
            "  }\n",
            "}",
        ),
    }
}

/// The keyword lists the descriptor documents, for consistency checks.
#[must_use]
pub fn motion_vocabularies() -> [(&'static [&'static str], &'static [MotionRow]); 4] {
    [
        (CUE_PRESETS, PRESETS),
        (CUE_TRIGGERS, TRIGGERS),
        (TRANSITION_KINDS, TRANSITIONS),
        (NAMED_EASINGS, NAMED_EASINGS_ROWS),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vocabulary_row_matches_the_engine_constants() {
        for (keywords, rows) in motion_vocabularies() {
            let documented: Vec<&str> = rows.iter().map(|(k, _)| *k).collect();
            assert_eq!(documented, keywords.to_vec());
        }
    }
}
