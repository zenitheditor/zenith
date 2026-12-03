use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::render::{RenderOptions, render_html, render_pdf_pages};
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
    assert!(html.contains("\"autoAdvanceMs\":6000,\"loop\":true"));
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
