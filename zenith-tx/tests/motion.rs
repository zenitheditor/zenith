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
