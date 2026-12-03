//! `code.unknown_language` and `text.collapsed_indent`: warnings that name the
//! fix when code or preformatted text would render wrong.

use zenith_core::parse::{KdlAdapter, KdlSource};
use zenith_core::validate;

#[test]
fn code_language_and_text_indent_warnings() {
    let src = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#f8fafc"
  }
  styles {}
  document id="d" {
    page id="p" w=(px)800 h=(px)600 {
      code id="ok" x=(px)10 y=(px)10 w=(px)300 h=(px)100 language="kdl" {
        content "node a=1"
      }
      code id="bad" x=(px)10 y=(px)200 w=(px)300 h=(px)100 language="klingon" {
        content "qapla"
      }
      text id="json" x=(px)400 y=(px)10 w=(px)300 h=(px)100 fill=(token)"color.fg" {
        span "{\n    \"op\": 1\n}"
      }
    }
  }
}
"##;
    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let report = validate(&doc);
    let subjects = |code: &str| -> Vec<String> {
        report
            .diagnostics
            .iter()
            .filter(|d| d.code == code)
            .filter_map(|d| d.subject_id.clone())
            .collect()
    };
    assert_eq!(subjects("code.unknown_language"), vec!["bad".to_owned()]);
    assert_eq!(subjects("text.collapsed_indent"), vec!["json".to_owned()]);
}
