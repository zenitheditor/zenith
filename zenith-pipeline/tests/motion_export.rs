use std::ops::ControlFlow;

use zenith_pipeline::io::{MemFs, NoConfig, PageRunner};
use zenith_pipeline::render::{
    FramesOptions, RenderOptions, render_frames, render_html, render_pdf_pages,
};
use zenith_pipeline::{Host, PolicyFlags};

const MOTION_DECK: &str = r##"zenith version=1 {
  project id="proj.motion" name="Motion Showcase"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#0f172a"
    token id="color.accent" type="color" value="#38bdf8"
    token id="color.fg" type="color" value="#f8fafc"
    token id="font.sans" type="fontFamily" value="Inter"
    token id="size.h1" type="dimension" value=(pt)32
    token id="motion.fast" type="duration" value=(ms)260
    token id="motion.spring" type="easing" {
      spring stiffness=260 damping=24 mass=1
    }
  }
  styles {}
  document id="doc.motion" {
    page id="page.1" w=(px)1280 h=(px)720 background=(token)"color.bg" auto-advance=(s)6 loop=#true {
      notes "Intro slide notes"
      rect id="card.hero" x=(px)100 y=(px)100 w=(px)200 h=(px)120 fill=(token)"color.accent" {
        motion morph-key="hero-card" {
          cue step=1 preset="fade-up" duration=(token)"motion.fast" easing=(token)"motion.spring"
        }
      }
      text id="text.sub" x=(px)100 y=(px)260 w=(px)500 h=(px)60 fill=(token)"color.fg" font-family=(token)"font.sans" font-size=(token)"size.h1" {
        span "Build step two"
        motion {
          cue step=2 preset="fade"
        }
      }
    }
    page id="page.2" w=(px)1280 h=(px)720 background=(token)"color.bg" {
      transition kind="morph" duration=(token)"motion.fast" easing=(token)"motion.spring"
      rect id="card.hero.expanded" x=(px)340 y=(px)180 w=(px)480 h=(px)240 fill=(token)"color.accent" {
        motion morph-key="hero-card"
      }
    }
  }
}
"##;

#[test]
fn html_export_embeds_baked_springs_notes_and_compiled_box_morphs() {
    let fs = MemFs::new();
    let cfg = NoConfig;
    let host = Host::new(&fs, &cfg);
    let flags = PolicyFlags::default();

    let artifact = render_html(host, MOTION_DECK, None, None, RenderOptions::new(&flags))
        .expect("render html");
    assert_eq!(artifact.pages, 2);

    let html = String::from_utf8(artifact.html).expect("utf8");
    assert!(html.contains("<title>Motion Showcase</title>"));
    assert!(html.contains("data-notes=\"Intro slide notes\""));
    assert!(html.contains("data-auto-advance=\"6000\""));
    assert!(html.contains("{\"loop\":true"));
    assert!(html.contains("linear(0, "));
    assert!(html.contains("\"stiffness\":260"));
    assert!(html.contains("\"morph_key\":\"hero-card\""));
    assert!(html.contains("\"to_id\":\"card.hero.expanded\""));
}

#[test]
fn pdf_expand_steps_emits_one_page_per_build_step() {
    let fs = MemFs::new();
    let cfg = NoConfig;
    let host = Host::new(&fs, &cfg);
    let flags = PolicyFlags::default();

    let compact =
        render_pdf_pages(host, MOTION_DECK, None, RenderOptions::new(&flags)).expect("compact pdf");
    let expanded = render_pdf_pages(
        host,
        MOTION_DECK,
        None,
        RenderOptions::new(&flags).with_expand_steps(true),
    )
    .expect("expanded pdf");

    // Count `/Type /Page` objects (excluding `/Type /Pages`).
    let count_pages = |bytes: &[u8]| -> usize {
        let s = String::from_utf8_lossy(bytes);
        s.matches("/Type /Page\n").count() + s.matches("/Type /Page ").count()
    };
    assert_eq!(count_pages(&compact.pdf), 2);
    // Page 1 expands to steps 0, 1, 2 (3 pages) + Page 2 has 0 steps (1 page) = 4 pages.
    assert_eq!(count_pages(&expanded.pdf), 4);
}

const PHASE4_EXPLAINER_DECK: &str = r##"zenith version=1 {
  project id="proj.explainer" name="Technical Explainer"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#0f172a"
    token id="color.accent" type="color" value="#38bdf8"
    token id="color.fg" type="color" value="#f8fafc"
    token id="font.mono" type="fontFamily" value="DejaVu Sans Mono"
    token id="stroke.thin" type="dimension" value=(px)2
  }
  styles {}
  document id="doc.explainer" {
    page id="page.1" w=(px)1280 h=(px)720 background=(token)"color.bg" {
      camera step=1 focus="shape.a" zoom=1.5 duration=(ms)420 easing="snappy"
      path id="shape.a" closed=#true fill=(token)"color.accent" {
        anchor x=(px)100 y=(px)100
        anchor x=(px)260 y=(px)100
        anchor x=(px)260 y=(px)220
        anchor x=(px)100 y=(px)220
        motion morph-key="blob" {
          cue step=1 preset="draw" duration=(ms)500
        }
      }
      path id="track.line" closed=#false stroke=(token)"color.fg" stroke-width=(token)"stroke.thin" {
        anchor x=(px)100 y=(px)400
        anchor x=(px)500 y=(px)400
      }
      rect id="dot.runner" x=(px)90 y=(px)390 w=(px)20 h=(px)20 fill=(token)"color.accent" {
        motion {
          cue step=2 preset="fade" follow="track.line" auto-orient=#true duration=(ms)600
        }
      }
      code id="snippet" x=(px)620 y=(px)120 w=(px)520 h=(px)200 font-family=(token)"font.mono" language="rust" {
        content "fn main() {\n  let x = 42;\n  println!(\"{x}\");\n}"
        motion {
          cue step=3 lines="2-3"
        }
      }
    }
    page id="page.2" w=(px)1280 h=(px)720 background=(token)"color.bg" {
      transition kind="morph" duration=(ms)480 easing="snappy"
      path id="shape.b" closed=#true fill=(token)"color.accent" {
        anchor x=(px)400 y=(px)200
        anchor x=(px)640 y=(px)240
        anchor x=(px)580 y=(px)460
        anchor x=(px)380 y=(px)420
        motion morph-key="blob"
      }
    }
  }
}
"##;

#[test]
fn html_export_emits_phase4_camera_draw_follow_code_lines_and_geometry_morph() {
    let fs = MemFs::new();
    let cfg = NoConfig;
    let host = Host::new(&fs, &cfg);
    let flags = PolicyFlags::default();

    let artifact = render_html(
        host,
        PHASE4_EXPLAINER_DECK,
        None,
        None,
        RenderOptions::new(&flags),
    )
    .expect("render phase 4 html");
    assert_eq!(artifact.pages, 2);

    let html = String::from_utf8(artifact.html).expect("utf8");
    assert!(
        html.contains("\"cameras\":[{\"step\":1"),
        "missing camera keyframe"
    );
    assert!(html.contains("\"draw\":true"), "missing draw cue flag");
    assert!(
        html.contains("\"follow_samples\":["),
        "missing follow_samples waypoints"
    );
    assert!(
        html.contains("\"lines\":\"2-3\""),
        "missing code line focus"
    );
    assert!(
        html.contains("\"geometry_morphs\":[{\"morph_key\":\"blob\""),
        "missing Procrustes geometry_morphs payload"
    );
    assert!(
        html.contains("function runGeometryMorph"),
        "missing GeometryMorph rAF runtime"
    );
}

struct MultiThreadTestRunner;

impl PageRunner for MultiThreadTestRunner {
    fn run(&self, count: usize, job: &(dyn Fn(usize) + Sync)) {
        std::thread::scope(|s| {
            let chunk = count.div_ceil(4).max(1);
            for start in (0..count).step_by(chunk) {
                let end = (start + chunk).min(count);
                s.spawn(move || {
                    for i in start..end {
                        job(i);
                    }
                });
            }
        });
    }
}

#[test]
fn streaming_frames_are_deterministic_across_threads_and_support_early_cancel() {
    let fs = MemFs::new();
    let cfg = NoConfig;
    let flags = PolicyFlags::default();
    let frames_opts = FramesOptions {
        fps: Some(4),
        png: true,
        batch_size: 4,
    };

    let host_seq = Host::new(&fs, &cfg);
    let mut seq_frames: Vec<Vec<u8>> = Vec::new();
    let seq_summary = render_frames(
        host_seq,
        MOTION_DECK,
        None,
        Some(1),
        RenderOptions::new(&flags).with_scale(0.25),
        frames_opts,
        &mut |frame| {
            seq_frames.push(frame.png);
            ControlFlow::Continue(())
        },
    )
    .expect("sequential render_frames");
    assert!(!seq_summary.cancelled);
    assert!(seq_frames.len() >= 4);
    assert_eq!(seq_summary.width, 320);
    assert_eq!(seq_summary.height, 180);
    assert!(seq_summary.manifest_json.contains("zenith-frames-v1"));

    let host_par = Host::new(&fs, &cfg).with_runner(&MultiThreadTestRunner);
    let mut par_frames: Vec<Vec<u8>> = Vec::new();
    let par_summary = render_frames(
        host_par,
        MOTION_DECK,
        None,
        Some(1),
        RenderOptions::new(&flags).with_scale(0.25),
        frames_opts,
        &mut |frame| {
            par_frames.push(frame.png);
            ControlFlow::Continue(())
        },
    )
    .expect("parallel render_frames");
    assert_eq!(seq_summary.emitted_frames, par_summary.emitted_frames);
    assert_eq!(
        seq_frames, par_frames,
        "1-thread and 4-thread PNG frame bytes must be bit-identical"
    );

    let mut cancelled_count = 0usize;
    let cancelled_summary = render_frames(
        host_seq,
        MOTION_DECK,
        None,
        Some(1),
        RenderOptions::new(&flags).with_scale(0.25),
        frames_opts,
        &mut |_| {
            cancelled_count += 1;
            if cancelled_count >= 2 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    )
    .expect("cancelled render_frames");
    assert!(cancelled_summary.cancelled);
    assert_eq!(cancelled_summary.emitted_frames, 2);
}

#[test]
fn streaming_frames_render_cross_page_fade_slide_and_morph_deterministically() {
    const TRANSITION_DECK: &str = r##"
zenith version=1 {
tokens format="zenith" {
    token id="bg1" type="color" value="#0F172A"
    token id="bg2" type="color" value="#111827"
    token id="bg3" type="color" value="#1E293B"
    token id="bg4" type="color" value="#020617"
    token id="sky" type="color" value="#38BDF8"
    token id="purple" type="color" value="#A855F7"
    token id="pink" type="color" value="#EC4899"
    token id="green" type="color" value="#22C55E"
    token id="amber" type="color" value="#F59E0B"
}
document id="transition-deck" {
    page id="p1" w=(px)320 h=(px)180 background=(token)"bg1" auto-advance=(ms)100 {
        rect id="card" x=(px)20 y=(px)40 w=(px)80 h=(px)80 fill=(token)"sky" {
            motion {
                morph-key "hero"
            }
        }
        path id="blob" fill=(token)"purple" closed=#true {
            anchor x=(px)140 y=(px)40
            anchor x=(px)220 y=(px)40
            anchor x=(px)220 y=(px)120
            anchor x=(px)140 y=(px)120
            motion {
                morph-key "shape"
            }
        }
    }
    page id="p2" w=(px)320 h=(px)180 background=(token)"bg2" {
        transition "morph" duration=(ms)500 easing="spring(220, 24)"
        rect id="card2" x=(px)180 y=(px)20 w=(px)120 h=(px)100 fill=(token)"sky" {
            motion {
                morph-key "hero"
            }
        }
        path id="blob2" fill=(token)"pink" closed=#true {
            anchor x=(px)60 y=(px)30
            anchor x=(px)120 y=(px)130
            anchor x=(px)20 y=(px)130
            motion {
                morph-key "shape"
            }
        }
    }
    page id="p3" w=(px)320 h=(px)180 background=(token)"bg3" {
        transition "slide" duration=(ms)400 easing="ease-out"
        rect id="panel" x=(px)40 y=(px)40 w=(px)240 h=(px)100 fill=(token)"green"
    }
    page id="p4" w=(px)320 h=(px)180 background=(token)"bg4" {
        transition "fade" duration=(ms)400 easing="linear"
        rect id="end" x=(px)80 y=(px)50 w=(px)160 h=(px)80 fill=(token)"amber"
    }
}
}
"##;

    let fs = MemFs::new();
    let cfg = NoConfig;
    let flags = PolicyFlags::default();
    let frames_opts = FramesOptions {
        fps: Some(10),
        png: true,
        batch_size: 4,
    };

    let host_seq = Host::new(&fs, &cfg);
    let mut seq_frames: Vec<(usize, Vec<u8>)> = Vec::new();
    let seq_summary = render_frames(
        host_seq,
        TRANSITION_DECK,
        None,
        None,
        RenderOptions::new(&flags),
        frames_opts,
        &mut |frame| {
            seq_frames.push((frame.page_index, frame.png));
            ControlFlow::Continue(())
        },
    )
    .expect("sequential transition frames");

    // 4 pages * 1 hold frame + morph(5) + slide(4) + fade(4) = 17 frames.
    assert_eq!(seq_summary.emitted_frames, 17);

    // Every transition emits intermediate frames distinct from both endpoints.
    let p1_hold = &seq_frames[0].1;
    let morph_mid = &seq_frames[3].1;
    let p2_hold = &seq_frames[6].1;
    assert_ne!(morph_mid, p1_hold, "morph mid-frame must differ from p1");
    assert_ne!(morph_mid, p2_hold, "morph mid-frame must differ from p2");

    let slide_mid = &seq_frames[8].1;
    let p3_hold = &seq_frames[11].1;
    assert_ne!(slide_mid, p2_hold, "slide mid-frame must differ from p2");
    assert_ne!(slide_mid, p3_hold, "slide mid-frame must differ from p3");

    let fade_mid = &seq_frames[13].1;
    let p4_hold = &seq_frames[16].1;
    assert_ne!(fade_mid, p3_hold, "fade mid-frame must differ from p3");
    assert_ne!(fade_mid, p4_hold, "fade mid-frame must differ from p4");

    // Multi-thread rendering must be bit-identical across every frame.
    let host_par = Host::new(&fs, &cfg).with_runner(&MultiThreadTestRunner);
    let mut par_frames: Vec<(usize, Vec<u8>)> = Vec::new();
    render_frames(
        host_par,
        TRANSITION_DECK,
        None,
        None,
        RenderOptions::new(&flags),
        frames_opts,
        &mut |frame| {
            par_frames.push((frame.page_index, frame.png));
            ControlFlow::Continue(())
        },
    )
    .expect("parallel transition frames");
    assert_eq!(
        seq_frames, par_frames,
        "1-thread and 4-thread transition frames must be bit-identical"
    );
}
