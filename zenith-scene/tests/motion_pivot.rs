//! Motion scale and rotation pivot on the node's center, and move cues keep a
//! node visible at step 0.

mod common;
use common::parse;
use zenith_core::default_provider;
use zenith_motion::MotionQuery;
use zenith_scene::{CompileOptions, DocumentPrep, PageCompiler, SceneCommand};

const DOC: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.k" type="color" value="#000000"
  }
  styles {}
  document id="d" {
    page id="p" w=(px)1000 h=(px)600 {
      rect id="card" x=(px)600 y=(px)100 w=(px)200 h=(px)100 fill=(token)"color.k" {
        motion {
          cue step=1 preset="pop" duration=(ms)400 easing="linear"
        }
      }
      frame id="box" x=(px)100 y=(px)300 w=(px)300 h=(px)200 {
        rect id="inner" x=(px)50 y=(px)50 w=(px)100 h=(px)40 fill=(token)"color.k" {
          motion {
            cue step=1 tx=200 duration=(ms)400 easing="linear"
            cue step=2 scale=2 duration=(ms)400 easing="linear"
          }
        }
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

/// The fixed point `(e / (1 - a), f / (1 - d))` of each pure-scale matrix.
fn scale_pivots(cmds: &[SceneCommand]) -> Vec<(f64, f64, f64)> {
    cmds.iter()
        .filter_map(|c| match c {
            SceneCommand::PushTransformMatrix { a, b, c, d, e, f }
                if b.abs() < 1e-12 && c.abs() < 1e-12 && (a - 1.0).abs() > 1e-9 =>
            {
                Some((*a, e / (1.0 - a), f / (1.0 - d)))
            }
            _ => None,
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn pop_scales_around_the_node_center() {
    let pivots = scale_pivots(&commands(MotionQuery::StepProgress {
        step: 1,
        t_ms: 200.0,
    }));
    assert!(
        pivots
            .iter()
            .any(|&(_, x, y)| near(x, 700.0) && near(y, 150.0)),
        "{pivots:?}"
    );
}

#[test]
fn nested_scale_pivots_on_the_moved_center() {
    // Step 1 moved `inner` 200 px right; step 2 scales it around its new center.
    let pivots = scale_pivots(&commands(MotionQuery::StepProgress {
        step: 2,
        t_ms: 200.0,
    }));
    // Static center (100+50+50, 300+50+20) = (200, 370), moved +200 in x.
    assert!(
        pivots
            .iter()
            .any(|&(_, x, y)| near(x, 400.0) && near(y, 370.0)),
        "{pivots:?}"
    );
}

#[test]
fn move_cue_keeps_the_node_visible_at_step_0() {
    let fills = |cmds: &[SceneCommand]| {
        cmds.iter()
            .filter(|c| {
                matches!(
                    c,
                    SceneCommand::FillRect { .. } | SceneCommand::FillPath { .. }
                )
            })
            .count()
    };
    let at0 = fills(&commands(MotionQuery::Step(0)));
    let settled = fills(&commands(MotionQuery::Step(2)));
    // `card` (pop entrance) is hidden at step 0; `inner` (move) is not.
    assert_eq!(settled, at0 + 1, "step 0: {at0}, settled: {settled}");
}
