use zenith_core::format::format_document;
use zenith_core::parse::{KdlAdapter, KdlSource};
use zenith_core::{Severity, strip_spans, validate};

#[test]
fn motion_tokens_page_metadata_and_inline_blocks_round_trip() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#0f172a"
    token id="color.fg" type="color" value="#f8fafc"
    token id="font.sans" type="fontFamily" value="Inter"
    token id="size.h1" type="dimension" value=(pt)36
    token id="motion.fast" type="duration" value=(ms)220
    token id="motion.spring" type="easing" {
      spring stiffness=260 damping=24 mass=1
    }
    token id="motion.ease" type="easing" {
      cubic-bezier 0.22 1 0.36 1
    }
  }
  styles {}
  document id="doc.deck" {
    page id="page.intro" w=(px)1920 h=(px)1080 background=(token)"color.bg" auto-advance=(s)5 loop=#true fps=60 {
      transition kind="morph" duration=(token)"motion.fast" easing=(token)"motion.spring"
      notes "Open with the core architecture."
      motion-defaults enter="fade-up" duration=(token)"motion.fast" easing=(token)"motion.ease"
      text id="text.headline" x=(px)120 y=(px)140 w=(px)800 h=(px)80 fill=(token)"color.fg" font-family=(token)"font.sans" font-size=(token)"size.h1" {
        span "Deterministic Motion"
        motion morph-key="hero-title" {
          cue step=1 preset="fade-up" duration=(token)"motion.fast" easing=(token)"motion.spring"
        }
      }
    }
    page id="page.two" w=(px)1920 h=(px)1080 background=(token)"color.bg" {
      text id="text.headline2" x=(px)120 y=(px)80 w=(px)800 h=(px)80 fill=(token)"color.fg" font-family=(token)"font.sans" font-size=(token)"size.h1" {
        span "Deterministic Motion"
        motion morph-key="hero-title"
      }
    }
  }
}
"##;

    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse motion doc");
    let report = validate(&doc);
    let errors: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected validation errors: {errors:?}"
    );
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|d| d.code == "token.unused" && d.message.contains("motion.")),
        "motion tokens should be counted as referenced: {:?}",
        report.diagnostics
    );

    let formatted = format_document(&doc).expect("format");
    let reparsed = KdlAdapter.parse(&formatted).expect("reparse");
    assert_eq!(strip_spans(doc), strip_spans(reparsed));
    let formatted_twice =
        format_document(&KdlAdapter.parse(&formatted).unwrap()).expect("format twice");
    assert_eq!(formatted, formatted_twice);
}

#[test]
fn motion_validation_flags_errors_and_choreography_hygiene() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#f8fafc"
    token id="motion.bad_spring" type="easing" {
      spring stiffness=200 damping=0 mass=1
    }
    token id="motion.bouncy" type="easing" {
      spring stiffness=400 damping=4 mass=1
    }
  }
  styles {}
  document id="doc.bad" {
    page id="page.1" w=(px)1280 h=(px)720 {
      rect id="r1" x=(px)10 y=(px)10 w=(px)100 h=(px)100 fill=(token)"color.fg" {
        motion morph-key="dup" {
          cue step=0 duration=(ms)-50 easing=(token)"motion.bad_spring"
          cue step=1 duration=(ms)2500 easing=(token)"motion.bouncy"
          cue step=2 duration=(token)"motion.missing" easing=(token)"motion.missing_ease"
        }
      }
      rect id="r2" x=(px)200 y=(px)10 w=(px)100 h=(px)100 fill=(token)"color.fg" {
        motion morph-key="dup"
      }
    }
  }
}
"##;

    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let report = validate(&doc);
    let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"motion.invalid_step_order"), "{codes:?}");
    assert!(codes.contains(&"motion.negative_duration"), "{codes:?}");
    assert!(codes.contains(&"motion.invalid_spring_params"), "{codes:?}");
    assert!(
        codes.contains(&"motion.unknown_duration_token"),
        "{codes:?}"
    );
    assert!(codes.contains(&"motion.unknown_easing_token"), "{codes:?}");
    assert!(codes.contains(&"motion.duplicate_morph_key"), "{codes:?}");
    assert!(codes.contains(&"motion.excessive_duration"), "{codes:?}");
    assert!(codes.contains(&"motion.high_overshoot_spring"), "{codes:?}");
    assert!(codes.contains(&"motion.unmatched_morph_key"), "{codes:?}");
}

#[test]
fn motion_keyword_and_target_typos_are_reported() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#f8fafc"
  }
  styles {}
  document id="doc.typos" {
    page id="page.one" w=(px)800 h=(px)600 {
      transition kind="dissolve"
      motion-defaults enter="fly-in"
      camera step=1 focus="ghost.node" zoom=1.5
      rect id="card" x=(px)10 y=(px)10 w=(px)100 h=(px)100 fill=(token)"color.fg" {
        motion {
          cue step=1 preset="slide-in" trigger="on-hover" easing="springy"
          cue step=2 preset="fade-up" follow="card"
        }
      }
    }
  }
}
"##;

    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let report = validate(&doc);
    let keyword: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.code == "motion.unknown_keyword")
        .map(|d| d.message.as_str())
        .collect();
    for needle in [
        "transition kind 'dissolve'",
        "motion-defaults enter 'fly-in'",
        "cue preset 'slide-in'",
        "cue trigger 'on-hover'",
        "easing 'springy'",
    ] {
        assert!(
            keyword.iter().any(|m| m.contains(needle)),
            "missing '{needle}' in {keyword:?}"
        );
    }
    let targets: Vec<&zenith_core::Diagnostic> = report
        .diagnostics
        .iter()
        .filter(|d| d.code == "motion.unknown_target")
        .collect();
    assert_eq!(targets.len(), 2, "{targets:?}");
    assert!(targets.iter().all(|d| d.severity == Severity::Error));
}

#[test]
fn documented_motion_keywords_and_on_page_targets_are_clean() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#f8fafc"
  }
  styles {}
  document id="doc.clean" {
    page id="page.one" w=(px)800 h=(px)600 {
      transition kind="slide" easing="snappy"
      motion-defaults enter="pop"
      camera step=1 focus="card" zoom=1.5
      path id="track" stroke=(token)"color.fg" {
        anchor x=(px)10 y=(px)10
        anchor x=(px)400 y=(px)300
      }
      rect id="card" x=(px)10 y=(px)10 w=(px)100 h=(px)100 fill=(token)"color.fg" {
        motion {
          cue step=1 preset="write" trigger="after-prev" easing="gentle"
          cue step=2 follow="track"
        }
      }
    }
  }
}
"##;

    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let report = validate(&doc);
    let bad: Vec<&str> = report
        .diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .filter(|c| *c == "motion.unknown_keyword" || *c == "motion.unknown_target")
        .collect();
    assert!(bad.is_empty(), "{:?}", report.diagnostics);
}

#[test]
fn step_holds_round_trip_and_need_a_duration() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)400 h=(px)300 {
      hold step=0 duration=(s)1.5
      hold step=2
    }
  }
}
"##;
    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let holds = &doc.body.pages[0].motion.holds;
    assert_eq!(holds.len(), 2);
    assert_eq!(holds[0].step, 0);
    assert_eq!(
        holds[0].duration.as_ref().and_then(|d| d.to_ms()),
        Some(1500.0)
    );
    let formatted = String::from_utf8(format_document(&doc).expect("format")).expect("utf8");
    assert!(
        formatted.contains("hold step=0 duration=(s)1.5"),
        "{formatted}"
    );
    let reparsed = KdlAdapter.parse(formatted.as_bytes()).expect("reparse");
    assert_eq!(strip_spans(reparsed), strip_spans(doc.clone()));
    let report = validate(&doc);
    let invalid: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.code == "motion.invalid_hold")
        .collect();
    assert_eq!(invalid.len(), 1, "{:?}", report.diagnostics);
    assert_eq!(invalid[0].severity, Severity::Error);
}

#[test]
fn two_cues_on_one_line_are_rejected() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)400 h=(px)400 {
      rect id="r" x=(px)0 y=(px)0 w=(px)100 h=(px)100 {
        motion { cue step=1 series="0" cue step=2 wobble=1 }
      }
      rect id="ok" x=(px)200 y=(px)0 w=(px)100 h=(px)100 {
        motion { cue step=1 preset="fade" }
      }
    }
  }
}
"##;
    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let report = validate(&doc);
    let hits: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.code == "motion.invalid_cue_entry")
        .collect();
    assert_eq!(hits.len(), 1, "{:?}", report.diagnostics);
    let hit = hits.first().expect("one hit");
    assert_eq!(hit.severity, Severity::Error);
    assert!(hit.message.contains("extra value `cue`"), "{}", hit.message);
    assert!(
        hit.message.contains("repeated property `step`"),
        "{}",
        hit.message
    );
    assert!(
        hit.message.contains("unknown property `wobble`"),
        "{}",
        hit.message
    );
}
