//! `lines` code focus and `follow` path travel in raster compiles.

mod common;
use common::parse;
use zenith_core::default_provider;
use zenith_motion::MotionQuery;
use zenith_scene::{CompileOptions, DocumentPrep, PageCompiler, SceneCommand};

const DOC: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="k" type="color" value="#ffffff"
  }
  styles {}
  document id="d" {
    page id="p" w=(px)800 h=(px)400 {
      code id="c" x=(px)0 y=(px)0 w=(px)300 h=(px)120 language="kdl" {
        content "a=1\nb=2\nc=3"
        motion { cue step=1 lines="2" }
      }
      path id="track" {
        anchor x=(px)400 y=(px)300
        anchor x=(px)700 y=(px)300
      }
      rect id="dot" x=(px)390 y=(px)290 w=(px)20 h=(px)20 fill=(token)"k" {
        motion { cue step=1 follow="track" duration=(ms)400 easing="linear" }
      }
    }
  }
}
"##;

fn commands(query: MotionQuery) -> Vec<SceneCommand> {
    let doc = parse(DOC);
    let prep = DocumentPrep::new(&doc, None, None);
    let fonts = default_provider();
    let compiler = PageCompiler::new(&prep, &fonts);
    compiler
        .compile_page_local_with_options(
            0,
            CompileOptions {
                emit_node_groups: false,
                motion_query: Some(query),
            },
        )
        .scene
        .commands
}

/// Glyph-run alpha by baseline, top to bottom.
fn line_alphas(cmds: &[SceneCommand]) -> Vec<u8> {
    let mut runs: Vec<(f64, u8)> = cmds
        .iter()
        .filter_map(|c| {
            if let SceneCommand::DrawGlyphRun { y, color, .. } = c {
                Some((*y, color.a))
            } else {
                None
            }
        })
        .collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    runs.dedup_by(|a, b| (a.0 - b.0).abs() < 0.5);
    runs.into_iter().map(|(_, a)| a).collect()
}

#[test]
fn lines_dim_every_other_line_from_their_step() {
    assert!(
        line_alphas(&commands(MotionQuery::Step(0)))
            .iter()
            .all(|&a| a == 255)
    );
    let at1 = line_alphas(&commands(MotionQuery::Step(1)));
    assert_eq!(at1.len(), 3, "{at1:?}");
    assert_eq!(at1[1], 255);
    assert!(at1[0] < 100 && at1[2] < 100, "{at1:?}");
}

/// The x translation pushed around the `dot` fill.
fn dot_shift(cmds: &[SceneCommand]) -> Option<f64> {
    cmds.iter().find_map(|c| {
        if let SceneCommand::FillRect { x, w, .. } = c
            && (*w - 20.0).abs() < 1e-9
        {
            Some(*x - 390.0)
        } else {
            None
        }
    })
}

#[test]
fn follow_moves_the_node_center_along_the_path() {
    // The dot center (400, 300) starts on the path start.
    assert_eq!(dot_shift(&commands(MotionQuery::Step(0))), Some(0.0));
    let mid = dot_shift(&commands(MotionQuery::StepProgress {
        step: 1,
        t_ms: 200.0,
    }))
    .expect("dot");
    assert!((mid - 150.0).abs() < 1.0, "{mid}");
    let end = dot_shift(&commands(MotionQuery::Step(1))).expect("dot");
    assert!((end - 300.0).abs() < 1.0, "{end}");
}

const CHART: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)800 h=(px)400 {
      chart id="ch" kind="bar" x=(px)0 y=(px)0 w=(px)600 h=(px)300 {
        series label="Revenue" 10.0 20.0
        series label="Costs" 5.0 8.0
        motion {
          cue step=1 series="Revenue"
          cue step=2 series="1"
        }
      }
    }
  }
}
"##;

fn chart_bars(query: MotionQuery) -> usize {
    let doc = parse(CHART);
    let prep = DocumentPrep::new(&doc, None, None);
    let fonts = default_provider();
    let compiler = PageCompiler::new(&prep, &fonts);
    compiler
        .compile_page_local_with_options(
            0,
            CompileOptions {
                emit_node_groups: false,
                motion_query: Some(query),
            },
        )
        .scene
        .commands
        .iter()
        .filter(|c| {
            if let SceneCommand::FillRect { w, h, .. } = c {
                *w < 200.0 && *h > 1.0
            } else {
                false
            }
        })
        .count()
}

#[test]
fn series_appear_at_their_steps_by_label_and_index() {
    let hidden = chart_bars(MotionQuery::Step(0));
    let one = chart_bars(MotionQuery::Step(1));
    let both = chart_bars(MotionQuery::Step(2));
    assert_eq!(one - hidden, 2, "Revenue adds its two bars at step 1");
    assert_eq!(both - one, 2, "series 1 adds its two bars at step 2");
}
