use zenith_core::parse::{KdlAdapter, KdlSource};
use zenith_tx::{Op, Permissions, Transaction, TxStatus, run_transaction};

const SRC: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.accent" type="color" value="#38bdf8"
  }
  styles {}
  document id="doc.1" {
    page id="page.1" w=(px)1280 h=(px)720 {
      rect id="card.1" x=(px)100 y=(px)100 w=(px)200 h=(px)120 fill=(token)"color.accent"
    }
  }
}
"##;

#[test]
fn motion_ops_apply_format_and_clear_cleanly() {
    let doc = KdlAdapter.parse(SRC.as_bytes()).expect("parse");
    let tx = Transaction {
        ops: vec![
            Op::SetPageTransition {
                page: "page.1".to_owned(),
                kind: Some("morph".to_owned()),
                duration_ms: Some(300.0),
                duration_token: None,
                easing: Some("snappy".to_owned()),
                easing_token: None,
            },
            Op::SetPageNotes {
                page: "page.1".to_owned(),
                notes: Some("Talk through the architecture.".to_owned()),
            },
            Op::SetNodeMotion {
                node: "card.1".to_owned(),
                morph_key: Some("hero".to_owned()),
                stagger_ms: None,
                step: Some(1),
                preset: Some("fade-up".to_owned()),
                trigger: None,
                delay_ms: None,
                duration_ms: Some(220.0),
                duration_token: None,
                easing: Some("ease-out".to_owned()),
                easing_token: None,
            },
        ],
        permissions: Permissions::default(),
    };

    let res = run_transaction(&doc, &tx).expect("run tx");
    assert_eq!(
        res.status,
        TxStatus::AcceptedWithWarnings,
        "tx diagnostics: {:?}",
        res.diagnostics
    );
    let out = &res.source_after;
    assert!(out.contains("transition kind=\"morph\""));
    assert!(out.contains("notes \"Talk through the architecture.\""));
    assert!(out.contains("motion morph-key=\"hero\""));
    assert!(out.contains("cue step=1 preset=\"fade-up\""));

    let doc2 = &res.document_after;
    let clear_tx = Transaction {
        ops: vec![
            Op::ClearNodeMotion {
                node: "card.1".to_owned(),
            },
            Op::SetPageNotes {
                page: "page.1".to_owned(),
                notes: None,
            },
            Op::SetPageTransition {
                page: "page.1".to_owned(),
                kind: None,
                duration_ms: None,
                duration_token: None,
                easing: None,
                easing_token: None,
            },
        ],
        permissions: Permissions::default(),
    };
    let cleared = run_transaction(doc2, &clear_tx).expect("run clear tx");
    assert_eq!(
        cleared.status,
        TxStatus::Accepted,
        "clear diagnostics: {:?}",
        cleared.diagnostics
    );
    let cleared_src = &cleared.source_after;
    assert!(!cleared_src.contains("transition "));
    assert!(!cleared_src.contains("notes "));
    assert!(!cleared_src.contains("motion "));
}

#[test]
fn patch_source_preserves_comments_across_all_motion_tx_ops() {
    const COMMENTED_SRC: &str = r##"// Top-level deck comment
zenith version=1 {
  tokens format="zenith-token-v1" {
    // Accent palette
    token id="color.accent" type="color" value="#38bdf8"
  }
  styles {}
  document id="doc.1" {
    // Opening slide
    page id="page.1" w=(px)1280 h=(px)720 {
      // Hero card node
      rect id="card.1" x=(px)100 y=(px)100 w=(px)200 h=(px)120 fill=(token)"color.accent"
    }
  }
}
"##;

    let doc0 = KdlAdapter.parse(COMMENTED_SRC.as_bytes()).expect("parse");
    let tx_add = Transaction {
        ops: vec![
            Op::SetPageTransition {
                page: "page.1".to_owned(),
                kind: Some("morph".to_owned()),
                duration_ms: Some(300.0),
                duration_token: None,
                easing: Some("snappy".to_owned()),
                easing_token: None,
            },
            Op::SetPageNotes {
                page: "page.1".to_owned(),
                notes: Some("Keep comments intact.".to_owned()),
            },
            Op::SetNodeMotion {
                node: "card.1".to_owned(),
                morph_key: Some("hero".to_owned()),
                stagger_ms: None,
                step: Some(1),
                preset: Some("fade-up".to_owned()),
                trigger: None,
                delay_ms: None,
                duration_ms: Some(220.0),
                duration_token: None,
                easing: Some("ease-out".to_owned()),
                easing_token: None,
            },
        ],
        permissions: Permissions::default(),
    };
    let res1 = run_transaction(&doc0, &tx_add).expect("run add tx");
    let patched1 =
        zenith_core::patch_source(COMMENTED_SRC, &doc0, &res1.document_after).expect("patch add");
    assert!(
        !patched1.reformatted,
        "adding motion ops must patch in place without reformatting:\n{}",
        patched1.text
    );
    for comment in [
        "// Top-level deck comment",
        "// Accent palette",
        "// Opening slide",
        "// Hero card node",
    ] {
        assert!(
            patched1.text.contains(comment),
            "lost comment {comment} after add:\n{}",
            patched1.text
        );
    }

    // Update cue in place and then clear all motion ops while keeping comments.
    let doc1 = KdlAdapter.parse(patched1.text.as_bytes()).expect("reparse");
    let tx_update = Transaction {
        ops: vec![Op::SetNodeMotion {
            node: "card.1".to_owned(),
            morph_key: Some("hero".to_owned()),
            stagger_ms: None,
            step: Some(1),
            preset: Some("scale-in".to_owned()),
            trigger: None,
            delay_ms: Some(50.0),
            duration_ms: Some(360.0),
            duration_token: None,
            easing: Some("spring(220, 24)".to_owned()),
            easing_token: None,
        }],
        permissions: Permissions::default(),
    };
    let res2 = run_transaction(&doc1, &tx_update).expect("run update tx");
    let patched2 = zenith_core::patch_source(&patched1.text, &doc1, &res2.document_after)
        .expect("patch update");
    assert!(
        !patched2.reformatted,
        "updating motion cue must patch in place without reformatting:\n{}",
        patched2.text
    );
    assert!(patched2.text.contains("// Hero card node"));
    assert!(patched2.text.contains("scale-in"));

    let doc2 = KdlAdapter
        .parse(patched2.text.as_bytes())
        .expect("reparse 2");
    let tx_clear = Transaction {
        ops: vec![
            Op::ClearNodeMotion {
                node: "card.1".to_owned(),
            },
            Op::SetPageNotes {
                page: "page.1".to_owned(),
                notes: None,
            },
            Op::SetPageTransition {
                page: "page.1".to_owned(),
                kind: None,
                duration_ms: None,
                duration_token: None,
                easing: None,
                easing_token: None,
            },
        ],
        permissions: Permissions::default(),
    };
    let res3 = run_transaction(&doc2, &tx_clear).expect("run clear tx");
    let patched3 = zenith_core::patch_source(&patched2.text, &doc2, &res3.document_after)
        .expect("patch clear");
    assert!(
        !patched3.reformatted,
        "clearing motion ops must patch in place without reformatting:\n{}",
        patched3.text
    );
    for comment in [
        "// Top-level deck comment",
        "// Accent palette",
        "// Opening slide",
        "// Hero card node",
    ] {
        assert!(
            patched3.text.contains(comment),
            "lost comment {comment} after clear:\n{}",
            patched3.text
        );
    }
}
