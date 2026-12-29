//! Work-count test for the per-render shaping cache in `PageCompiler`.

use zenith_core::{KdlAdapter, KdlSource, default_provider};
use zenith_scene::{DocumentPrep, PageCompiler};

#[test]
fn repeated_paginated_table_words_shape_once_in_prepass() {
    let words = [
        "Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India", "Juliet",
    ];
    let mut rows = String::new();
    for i in 0..500usize {
        let w = words[i % words.len()];
        rows.push_str(&format!(
            r#"        row {{
          cell {{ rect id="r{i}_r" x=(px)0 y=(px)0 w=(px)100 h=(px)20 fill=(token)"color.bg" }}
          cell {{ text id="r{i}_t" font-size=(token)"type.body" fill=(token)"color.ink" {{ span "{w}" }} }}
        }}
"#
        ));
    }
    let src = format!(
        r##"zenith version=1 {{
  project id="proj.cache" name="Cache"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)10
    token id="space.zero" type="dimension" value=(px)0
  }}
  styles {{}}
  document id="doc.cache" title="Cache" {{
    page id="p1" w=(px)400 h=(px)400 background=(token)"color.bg" {{
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)200 gap=(token)"space.zero" cell-padding=(token)"space.zero" paginate=#true {{
        column width=(px)180
        column width=(px)180
{rows}      }}
    }}
  }}
}}"##
    );

    let doc = KdlAdapter.parse(src.as_bytes()).expect("parse");
    let fonts = default_provider();
    let prep = DocumentPrep::new(&doc, None, None);
    let compiler = PageCompiler::new(&prep, &fonts);

    let stats = compiler.shape_cache_stats();
    // Exact work-count derivation for 500 rows sharing 10 distinct words in 1 style:
    // - 10 distinct words shaped via `shape_with_fallback` (one entry per word).
    // - 1 space (" ") shaped via `shape` for inter-word spacing / metrics.
    // Total = 11 shaped calls in the pre-pass.
    assert_eq!(
        stats.shaped_calls, 11,
        "expected 11 shaped calls (10 words + 1 space), got {stats:?}"
    );
    assert!(
        stats.hits >= 400,
        "expected >= 400 cache hits across 500 paginated rows, got {stats:?}"
    );
    assert!(
        compiler.page_count() > 1,
        "table must paginate over several pages, got {}",
        compiler.page_count()
    );
}
