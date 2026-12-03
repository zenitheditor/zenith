//! `zenith schema motion`: the motion grammar, its vocabularies, and which
//! export renders each feature.

use serde::Serialize;
use zenith_core::schema as core_schema;
use zenith_core::schema::MotionRow;

use crate::commands::serialize_pretty;

/// One `name — meaning` row in the JSON output.
#[derive(Serialize)]
struct Row {
    name: &'static str,
    meaning: &'static str,
}

/// JSON output of `zenith schema motion --json`.
#[derive(Serialize)]
struct MotionOutput {
    schema: &'static str,
    summary: &'static str,
    step_model: &'static str,
    page_attributes: Vec<Row>,
    page_children: Vec<Row>,
    node_block: &'static str,
    cue_attributes: Vec<Row>,
    presets: Vec<Row>,
    triggers: Vec<Row>,
    transitions: Vec<Row>,
    named_easings: Vec<Row>,
    export_support: Vec<Row>,
    example: &'static str,
}

fn rows(src: &[MotionRow]) -> Vec<Row> {
    src.iter()
        .map(|&(name, meaning)| Row { name, meaning })
        .collect()
}

fn push_rows(text: &mut String, heading: &str, src: &[MotionRow]) {
    text.push_str(&format!("\n{heading}:\n"));
    let width = src.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
    for &(name, meaning) in src {
        text.push_str(&format!("  {name:<width$}  —  {meaning}\n"));
    }
}

/// `zenith schema motion`. Returns `(stdout, exit_code)`.
pub fn motion(json: bool) -> (String, u8) {
    let d = core_schema::motion_descriptor();
    if json {
        let out = MotionOutput {
            schema: "zenith-schema-v1",
            summary: d.summary,
            step_model: d.step_model,
            page_attributes: rows(d.page_attributes),
            page_children: rows(d.page_children),
            node_block: d.node_block,
            cue_attributes: rows(d.cue_attributes),
            presets: rows(d.presets),
            triggers: rows(d.triggers),
            transitions: rows(d.transitions),
            named_easings: rows(d.named_easings),
            export_support: rows(d.export_support),
            example: d.example,
        };
        return (serialize_pretty(&out), 0);
    }

    let mut text = format!("motion: {}\n", d.summary);
    text.push_str(&format!("\nStep model:\n  {}\n", d.step_model));
    push_rows(&mut text, "Page attributes", d.page_attributes);
    push_rows(&mut text, "Page children", d.page_children);
    text.push_str(&format!(
        "\nNode block:\n  {}\n",
        d.node_block.replace('\n', "\n  ")
    ));
    push_rows(&mut text, "Cue attributes", d.cue_attributes);
    push_rows(&mut text, "Presets", d.presets);
    push_rows(&mut text, "Triggers", d.triggers);
    push_rows(&mut text, "Transitions", d.transitions);
    push_rows(&mut text, "Named easings", d.named_easings);
    push_rows(&mut text, "Export support", d.export_support);
    text.push_str(&format!(
        "\nExample:\n  {}\n",
        d.example.replace('\n', "\n  ")
    ));
    text.push_str(
        "\nEdit motion with tx ops `set_page_transition`, `set_page_notes`, `set_node_motion`, \
         and `clear_node_motion` (`zenith schema op <name>`). Motion diagnostics: \
         `zenith schema diagnostics motion`.",
    );
    (text, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_output_names_every_vocabulary_keyword() {
        let (text, code) = motion(false);
        assert_eq!(code, 0);
        for (keywords, _) in core_schema::motion_vocabularies() {
            for keyword in keywords {
                assert!(text.contains(keyword), "missing '{keyword}'");
            }
        }
        for heading in [
            "Step model:",
            "Export support:",
            "Example:",
            "set_node_motion",
        ] {
            assert!(text.contains(heading), "missing '{heading}'");
        }
    }

    #[test]
    fn json_output_carries_vocabularies() {
        let (text, code) = motion(true);
        assert_eq!(code, 0);
        let v: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(v["schema"], "zenith-schema-v1");
        assert_eq!(
            v["presets"].as_array().map(Vec::len),
            Some(zenith_core::ast::CUE_PRESETS.len())
        );
        assert!(
            v["export_support"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        );
    }

    #[test]
    fn example_document_validates_without_motion_diagnostics() {
        let d = core_schema::motion_descriptor();
        let src = format!(
            "zenith version=1 {{\n  tokens format=\"zenith-token-v1\" {{}}\n  styles {{}}\n  document id=\"d\" {{\n{}\n  }}\n}}\n",
            d.example
        );
        let doc =
            zenith_core::parse::KdlSource::parse(&zenith_core::parse::KdlAdapter, src.as_bytes())
                .expect("example parses");
        let report = zenith_core::validate(&doc);
        let motion: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|diag| diag.code.starts_with("motion."))
            .collect();
        assert!(motion.is_empty(), "{motion:?}");
    }
}
