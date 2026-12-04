//! Page camera in raster compiles: identity before its step, then a zoom about
//! the page center, and `focus` centering a node while the view stays inside
//! the page.

mod common;
use common::parse;
use zenith_core::default_provider;
use zenith_motion::MotionQuery;
use zenith_scene::{CompileOptions, DocumentPrep, PageCompiler, SceneCommand};

fn camera_matrix(src: &str, query: MotionQuery) -> Option<[f64; 6]> {
    let doc = parse(src);
    let prep = DocumentPrep::new(&doc, None, None);
    let fonts = default_provider();
    let compiler = PageCompiler::new(&prep, &fonts);
    let scene = compiler
        .compile_page_local_with_options(
            0,
            CompileOptions {
                emit_node_groups: false,
                motion_query: Some(query),
            },
        )
        .scene;
    // The camera transform is the first command after the media clip.
    match scene.commands.get(1) {
        Some(SceneCommand::PushTransformMatrix { a, b, c, d, e, f }) => {
            Some([*a, *b, *c, *d, *e, *f])
        }
        _ => None,
    }
}

const ZOOM: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="k" type="color" value="#000000"
  }
  styles {}
  document id="d" {
    page id="p" w=(px)1000 h=(px)500 {
      camera step=1 zoom=2 duration=(ms)400 easing="linear"
      rect id="r" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fill=(token)"k"
    }
  }
}
"##;

#[test]
fn camera_waits_for_its_step_then_zooms_about_the_center() {
    assert_eq!(camera_matrix(ZOOM, MotionQuery::Step(0)), None);
    let m = camera_matrix(ZOOM, MotionQuery::Step(1)).expect("camera");
    assert!((m[0] - 2.0).abs() < 1e-9);
    // The page center (500, 250) stays fixed.
    assert!((m[0] * 500.0 + m[4] - 500.0).abs() < 1e-9);
    assert!((m[3] * 250.0 + m[5] - 250.0).abs() < 1e-9);
    let mid = camera_matrix(
        ZOOM,
        MotionQuery::StepProgress {
            step: 1,
            t_ms: 200.0,
        },
    )
    .expect("camera");
    assert!((mid[0] - 1.5).abs() < 1e-9);
}

#[test]
fn focus_centers_the_focused_node() {
    let src = ZOOM
        .replace("camera step=1 zoom=2", "camera step=1 focus=\"r\" zoom=2")
        .replace("x=(px)0 y=(px)0 w=(px)100", "x=(px)400 y=(px)200 w=(px)100");
    let m = camera_matrix(&src, MotionQuery::Step(1)).expect("camera");
    // The node center (450, 250) lands on the page center.
    assert!((m[0] * 450.0 + m[4] - 500.0).abs() < 1e-9, "{m:?}");
    assert!((m[3] * 250.0 + m[5] - 250.0).abs() < 1e-9, "{m:?}");
}

#[test]
fn focus_on_a_corner_node_keeps_the_view_inside_the_page() {
    let src = ZOOM.replace("camera step=1 zoom=2", "camera step=1 focus=\"r\" zoom=2");
    let m = camera_matrix(&src, MotionQuery::Step(1)).expect("camera");
    // The node sits in the top-left corner. The view stops at the page
    // corner: page (0, 0) stays at view (0, 0).
    assert!(m[4].abs() < 1e-9 && m[5].abs() < 1e-9, "{m:?}");
}
