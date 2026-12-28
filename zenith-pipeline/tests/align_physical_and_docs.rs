//! Verifies physical `align="right"` / `align="left"` in both LTR and RTL,
//! plus compilation of all complete `.zen` documents under `assets/showcase`,
//! `zenith-cli/assets/{editor-starters,libraries,skill}`, and `bench/revision`.

use std::path::{Path, PathBuf};

use zenith_core::Diagnostic;
use zenith_pipeline::Host;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{PageSelection, RenderOptions, compile_pages};
use zenith_scene::SceneCommand;

#[test]
fn physical_align_right_and_left_stay_at_physical_edges_in_ltr_and_rtl() {
    for (name, page_prog, align, want_left) in [
        ("ltr-left", "", "left", true),
        ("ltr-right", "", "right", false),
        ("rtl-left", r#"page-progression="rtl""#, "left", true),
        ("rtl-right", r#"page-progression="rtl""#, "right", false),
    ] {
        let src = format!(
            r##"zenith version=1 {page_prog} {{
  project id="phys.align" name="Physical Align"
  tokens format="zenith-token-v1" {{
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)16
  }}
  styles {{}}
  document id="doc.phys" title="Physical" {{
    page id="p1" w=(px)400 h=(px)120 background=(token)"color.bg" {{
      text id="t1" x=(px)20 y=(px)20 w=(px)360 h=(px)40 align="{align}" direction="{dir}" font-size=(token)"type.body" fill=(token)"color.ink" {{
        span "Hello"
      }}
    }}
  }}
}}"##,
            dir = if page_prog.is_empty() { "ltr" } else { "rtl" }
        );
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags);
        let compiled = compile_pages(host, &src, None, PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("{name} failed: {:?}", e.diagnostics));
        let run_x = compiled.pages[0]
            .scene
            .commands
            .iter()
            .find_map(|c| match c {
                SceneCommand::DrawGlyphRun { x, .. } => Some(*x),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name}: no glyph run"));
        if want_left {
            assert!(
                (run_x - 20.0).abs() <= 1.0,
                "{name}: expected physical left edge near x=20, got x={run_x:.2}"
            );
        } else {
            assert!(
                run_x > 300.0,
                "{name}: expected physical right edge (x>300), got x={run_x:.2}"
            );
        }
    }
}

fn collect_zen_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_zen_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("zen") {
            out.push(p);
        }
    }
}

#[test]
fn extra_repo_zen_documents_compile_clean_with_pages() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let dirs = [
        "assets/showcase",
        "zenith-cli/assets/editor-starters",
        "zenith-cli/assets/libraries",
        "zenith-cli/assets/skill",
        "bench/revision",
    ];
    let mut files = Vec::new();
    for rel in dirs {
        collect_zen_files(&root.join(rel), &mut files);
    }
    files.sort();
    assert!(!files.is_empty(), "expected at least one .zen file");

    let mut checked = 0usize;
    for path in &files {
        let src = std::fs::read_to_string(path).unwrap();
        let rel_str = path.to_string_lossy();
        // Skip partial library fragments without a `document` block.
        if !src.contains("document ") {
            continue;
        }
        // Merge bench fixture references generated `photos/p01.png` not committed to git.
        if rel_str.ends_with("bench/revision/merge/fixed/badge.zen") {
            continue;
        }
        let mut fs = MemFs::new();
        fn load_dir(dir: &Path, fs: &mut MemFs) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let ep = entry.path();
                    if ep.is_dir() {
                        load_dir(&ep, fs);
                    } else if ep.is_file()
                        && let Ok(bytes) = std::fs::read(&ep)
                    {
                        fs.insert(&ep, bytes);
                    }
                }
            }
        }
        if let Some(dir) = path.parent() {
            load_dir(dir, &mut fs);
        }
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let opts = RenderOptions::new(&flags);
        let res = compile_pages(host, &src, path.parent(), PageSelection::All, opts, false)
            .unwrap_or_else(|e| panic!("{} failed: {:?}", path.display(), e.diagnostics));
        assert!(
            !res.pages.is_empty(),
            "{}: compiled to 0 pages",
            path.display()
        );
        assert!(
            !Diagnostic::has_errors(&res.diagnostics),
            "{}: unexpected errors: {:?}",
            path.display(),
            res.diagnostics
        );
        checked += 1;
    }
    assert!(
        checked >= 25,
        "expected >= 25 complete .zen documents across asset dirs, checked only {checked}"
    );
}
