# Motion

Zenith animates `.zen` pages through page transitions, numbered build steps, and cross-page morphs. The grammar, every preset, and the export support table live in `zenith schema motion`. Run it before writing motion. This file covers the render and review loop.

## Choose the export

| Goal | Command |
| --- | --- |
| Clickable deck with notes | `zenith render deck.zen --html deck.html` |
| Video | `zenith render deck.zen --video out.mp4` |
| Frames to inspect or edit elsewhere | `zenith render deck.zen --frames frames/` |
| Handout of every build step | `zenith render deck.zen --pdf steps.pdf --expand-steps` |

- **Encoders:** `--video` encodes in-process. H.264 is the default; pass `--codec av1` for smaller files, or `--encoder nvenc` on an NVIDIA build.
- **Export gaps:** frames and MP4 do not render every cue yet. Read the `Export support` rows of `zenith schema motion` before you pick a feature for a video.
- **Audio:** Zenith writes silent video. A video tool adds music or voice afterwards.

## Pace a video

- **Step length:** set `auto-advance` on the first page. Every step on every page then lasts that long, unless the page sets its own value.
- **Default:** without `auto-advance`, a step lasts its longest cue plus 0.6 s.
- **Long motion:** a step lasts at least its longest cue or camera move, plus 1/60 s. A spring cue without `duration` runs to its settle time and can outlast `auto-advance`. Set `duration` on spring cues to keep the length predictable.
- **Total length:** the sum over pages of `(max step + 1) × step length`, plus each `transition` duration. Check it against the brief before rendering.
- **Frame rate:** set `fps` on the first page, or pass `--fps`. Clip length is the same at any `fps` to within one frame, so a low-fps proof measures the final length.
- **Cost:** settled frames are cached. Long holds are cheap. Every animated frame renders once.

## Review the motion

1. Run `zenith validate deck.zen` and fix every `motion.*` diagnostic. A warning names a keyword the engine ignores.
2. Run `zenith render deck.zen --frames frames/ --scale 0.5` for a fast proof.
3. Read `frames/manifest.json`. Its `timeline` lists every transition and step with `start_frame` and `start_sec`. Its `events` list every cue, camera move, and page transition, by `kind`. Each has `start_sec`, `arrive_sec`, `end_sec`, and, where it applies, `node`, page `box`, and `from`/`to` pose `[tx, ty, scale, rotate, opacity]`. A camera's scale is its zoom. Place a hit sound at `arrive_sec`: the moment the motion first reaches its target. A spring arrives well before `end_sec`.
4. Read the frames at each `start_frame`, mid-motion, and at each settled hold. Frame `N` sits at `(N - 1) / fps` seconds.
5. Fix the source, then render the final MP4 at full scale.

A morph needs the same `morph-key` on both pages and `transition kind="morph"` on the later page. `motion.unmatched_morph_key` names a key with no partner.
