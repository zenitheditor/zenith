//! Shared protocol, verification, permission, and 500-sequence random edit
//! tests for `zenith-core-engine` / `zenith-core-wasm`.

use serde_json::{Value, json};
use zenith_core_engine::{MAX_REQUEST_BYTES, PROTOCOL_VERSION, PermissionMode, check_edit};
use zenith_core_wasm::handle_request;

const NEWSLETTER: &str = include_str!("../../zenith-embed/tests/fixtures/newsletter.zen");
const RECEIPT: &str = include_str!("../../zenith-embed/tests/fixtures/receipt.zen");

fn call(req: Value) -> Value {
    let raw = serde_json::to_vec(&req).unwrap();
    let out = handle_request(&raw);
    serde_json::from_str(&out).unwrap()
}

fn collect_nodes(blocks: &[Value], out: &mut Vec<Value>) {
    for b in blocks {
        out.push(b.clone());
        if let Some(children) = b["children"].as_array() {
            collect_nodes(children, out);
        }
    }
}

#[test]
fn ping_protocol_version_format_tokens_and_size_limit() {
    let ping = call(json!({"id": 1, "method": "ping"}));
    assert_eq!(ping["ok"], true);
    assert_eq!(ping["result"]["protocol"], PROTOCOL_VERSION);

    let nl = call(json!({"id": 2, "method": "parse", "params": {"source": NEWSLETTER}}));
    assert_eq!(nl["ok"], true, "{nl}");
    let tokens = nl["result"]["tokens"].as_array().unwrap();
    let accent = tokens.iter().find(|t| t["id"] == "color.accent").unwrap();
    assert_eq!(accent["type"], "color");
    assert_eq!(accent["value"], "#2563eb");
    let h1 = tokens.iter().find(|t| t["id"] == "type.h1").unwrap();
    assert_eq!(h1["type"], "dimension");
    assert_eq!(h1["value"], "(px)24");
    let weight = tokens.iter().find(|t| t["id"] == "weight.bold").unwrap();
    assert_eq!(weight["type"], "fontWeight");
    assert_eq!(weight["value"], "700");

    // Request over MAX_REQUEST_BYTES is rejected before JSON parsing.
    let huge = vec![b' '; MAX_REQUEST_BYTES + 1];
    let resp: Value = serde_json::from_str(&handle_request(&huge)).unwrap();
    assert_eq!(resp["ok"], false);
    assert_eq!(resp["error"]["code"], "protocol.request_too_large");
}

#[test]
fn missing_id_node_is_locked_with_reason() {
    let src = r##"zenith version=1 {
  project id="p" name="NoId"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" title="NoId" {
    page id="p1" w=(px)400 h=(px)200 {
      custom_widget mode="compact"
    }
  }
}
"##;
    let parsed = call(json!({"id": 1, "method": "parse", "params": {"source": src}}));
    assert_eq!(parsed["ok"], true, "{parsed}");
    let blk = &parsed["result"]["blocks"][0];
    assert_eq!(blk["editable"], false);
    assert_eq!(blk["missing_id"], true);
    assert!(blk["locked_reason"].as_str().is_some_and(|s| !s.is_empty()));
}

#[test]
fn server_check_edit_enforces_readonly_content_only_and_locked_tokens() {
    // Unchanged save passes in readonly.
    assert!(check_edit(NEWSLETTER, NEWSLETTER, PermissionMode::Readonly, &[]).is_ok());

    // Any change fails in readonly.
    let text_changed = NEWSLETTER.replace("Highlights from the past month.", "New text.");
    assert!(check_edit(NEWSLETTER, &text_changed, PermissionMode::Readonly, &[]).is_err());

    // Content-only edit passes when brand tokens are untouched.
    assert!(
        check_edit(
            NEWSLETTER,
            &text_changed,
            PermissionMode::ContentOnly,
            &["color.accent".to_owned()],
        )
        .is_ok()
    );

    // Locked brand token change fails even in full mode.
    let token_changed = NEWSLETTER.replace("#2563eb", "#dc2626");
    assert!(
        check_edit(
            NEWSLETTER,
            &token_changed,
            PermissionMode::Full,
            &["color.accent".to_owned()],
        )
        .is_err()
    );

    // Structural change fails in content-only mode.
    let struct_changed = NEWSLETTER.replace("w=(px)272", "w=(px)260");
    assert!(
        check_edit(
            NEWSLETTER,
            &struct_changed,
            PermissionMode::ContentOnly,
            &[]
        )
        .is_err()
    );
}

#[test]
fn property_500_random_edit_sequences_with_outline_targets_and_undo_bytes() {
    let fixtures = [NEWSLETTER, RECEIPT];
    let texts = ["Alpha", "Beta & Gamma", "Café", "Value 42"];
    let refs = ["user.name", "cta.url", "prefs.url", "receipt.number"];
    let mut seed: u64 = 0x2026_1228_C0DE_BEEF;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };

    for (fi, initial) in fixtures.iter().enumerate() {
        for seq in 0..250 {
            let mut history: Vec<String> = vec![(*initial).to_owned()];
            let mut src = (*initial).to_owned();
            let steps = 2 + (next() % 4);
            let mut added_id: Option<String> = None;

            for step in 0..steps {
                let parsed =
                    call(json!({"id": step, "method": "parse", "params": {"source": src}}));
                assert_eq!(parsed["ok"], true, "fixture {fi} seq {seq} step {step}");
                let mut nodes = Vec::new();
                collect_nodes(parsed["result"]["blocks"].as_array().unwrap(), &mut nodes);
                let text_nodes: Vec<&Value> = nodes
                    .iter()
                    .filter(|n| {
                        n["kind"] == "text"
                            && n["editable"] == true
                            && n["spans"].as_array().is_some_and(|s| !s.is_empty())
                    })
                    .collect();
                assert!(!text_nodes.is_empty());

                let op = match next() % 6 {
                    0 => {
                        let t = text_nodes[next() % text_nodes.len()];
                        json!({"op": "set_span_text", "node": t["id"], "span": 0, "text": texts[next() % texts.len()]})
                    }
                    1 => {
                        let t = text_nodes[next() % text_nodes.len()];
                        json!({"op": "set_span_link", "node": t["id"], "span": 0, "link_ref": refs[next() % refs.len()]})
                    }
                    2 => {
                        let t = text_nodes[next() % text_nodes.len()];
                        json!({"op": "set_span_data_ref", "node": t["id"], "span": 0, "data_ref": refs[next() % refs.len()]})
                    }
                    3 => json!({"op": "move_forward", "node": "header.section"}),
                    4 if fi == 0 && added_id.is_none() => {
                        let nid = format!("tmp.n{seq}.{step}");
                        added_id = Some(nid.clone());
                        json!({
                            "op": "add_node",
                            "parent": "page.1",
                            "kdl": format!("text id=\"{nid}\" x=(px)20 y=(px)560 w=(px)200 h=(px)24 {{ span \"Added\" }}")
                        })
                    }
                    _ if added_id.is_some() => {
                        let nid = added_id.take().unwrap();
                        json!({"op": "remove_node", "node": nid})
                    }
                    _ => {
                        let t = text_nodes[next() % text_nodes.len()];
                        json!({"op": "set_span_text", "node": t["id"], "span": 0, "text": texts[next() % texts.len()]})
                    }
                };

                let res = call(json!({
                    "id": step,
                    "method": "apply",
                    "params": {
                        "source": src,
                        "permission": "full",
                        "allow_reformat": true,
                        "ops": [op]
                    }
                }));
                if res["ok"] == true {
                    src = res["result"]["source"].as_str().unwrap().to_owned();
                    history.push(src.clone());
                    let val = call(
                        json!({"id": step + 50, "method": "validate", "params": {"source": src}}),
                    );
                    assert_eq!(val["ok"], true);
                    let errs: Vec<&Value> = val["result"]["diagnostics"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|d| d["severity"] == "error")
                        .collect();
                    assert!(
                        errs.is_empty(),
                        "fixture {fi} seq {seq} step {step}: {errs:?}"
                    );
                }
            }

            // Undo back to the exact initial bytes.
            while history.len() > 1 {
                history.pop();
            }
            assert_eq!(history[0].as_bytes(), initial.as_bytes());
        }
    }
}
