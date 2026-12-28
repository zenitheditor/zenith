//! Integration tests for `set_span_link` and `set_span_data_ref` transaction ops.

use zenith_core::{KdlAdapter, KdlSource, patch_source};
use zenith_tx::{Transaction, TxStatus, run_transaction};

const SAMPLE: &str = r##"zenith version=1 {
  project id="p" name="Links"
  // Keep this comment untouched
  document id="doc.links" title="Links" {
    page id="page.1" w=(px)600 h=(px)400 {
      frame id="row.1" layout="row" x=(px)20 y=(px)20 w=(px)560 h=(px)60 {
        text id="cta" {
          span "Open" link="https://example.com"
        }
      }
      // Footer comment must survive
      text id="greeting" x=(px)20 y=(px)100 w=(px)400 h=(px)30 {
        span "World"
      }
    }
  }
}
"##;

#[test]
fn set_span_link_and_data_ref_patch_preserving_comments() {
    let before = KdlAdapter.parse(SAMPLE.as_bytes()).unwrap();
    let tx: Transaction = serde_json::from_str(
        r#"{"ops":[
            {"op":"set_span_link","node":"cta","span":0,"link_ref":"action_url","link":"https://fallback.example"},
            {"op":"set_span_data_ref","node":"greeting","span":0,"data_ref":"user.name"}
        ]}"#,
    )
    .unwrap();
    let res = run_transaction(&before, &tx).unwrap();
    assert_eq!(res.status, TxStatus::Accepted, "{:?}", res.diagnostics);

    let after = KdlAdapter.parse(res.source_after.as_bytes()).unwrap();
    let patched = patch_source(SAMPLE, &before, &after).unwrap();
    assert!(!patched.reformatted, "expected surgical in-place patch");
    assert!(patched.text.contains("// Keep this comment untouched"));
    assert!(patched.text.contains("// Footer comment must survive"));
    assert!(patched.text.contains("link-ref=\"action_url\""));
    assert!(patched.text.contains("link=\"https://fallback.example\""));
    assert!(patched.text.contains("data-ref=\"user.name\""));

    // Clear with explicit null.
    let clear_tx: Transaction = serde_json::from_str(
        r#"{"ops":[
            {"op":"set_span_link","node":"cta","span":0,"link_ref":null},
            {"op":"set_span_data_ref","node":"greeting","span":0,"data_ref":null}
        ]}"#,
    )
    .unwrap();
    let cleared = run_transaction(&after, &clear_tx).unwrap();
    assert_eq!(cleared.status, TxStatus::Accepted);
    assert!(!cleared.source_after.contains("link-ref="));
    assert!(!cleared.source_after.contains("data-ref="));
    assert!(
        cleared
            .source_after
            .contains("link=\"https://fallback.example\"")
    );
}

#[test]
fn set_span_link_and_data_ref_reject_invalid_targets() {
    let doc = KdlAdapter.parse(SAMPLE.as_bytes()).unwrap();
    let bad_span: Transaction = serde_json::from_str(
        r#"{"ops":[{"op":"set_span_link","node":"cta","span":9,"link":"https://x.example"}]}"#,
    )
    .unwrap();
    let res = run_transaction(&doc, &bad_span).unwrap();
    assert_eq!(res.status, TxStatus::Rejected);
    assert!(res.diagnostics.iter().any(|d| d.code == "tx.invalid_value"));

    let bad_node_kind: Transaction = serde_json::from_str(
        r#"{"ops":[{"op":"set_span_data_ref","node":"row.1","span":0,"data_ref":"x"}]}"#,
    )
    .unwrap();
    let res2 = run_transaction(&doc, &bad_node_kind).unwrap();
    assert_eq!(res2.status, TxStatus::Rejected);
    assert!(
        res2.diagnostics
            .iter()
            .any(|d| d.code == "tx.unsupported_property")
    );
}
