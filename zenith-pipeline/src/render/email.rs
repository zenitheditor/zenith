//! Responsive table-based HTML + plain-text email export pipeline.

use std::collections::BTreeMap;
use std::path::Path;

use zenith_core::{AssetKind, AssetProvider, BytesAssetProvider, Diagnostic, Document};
use zenith_scene::{
    DocumentPrep, EmailAttachment, EmailCompileOptions, PreloadedEmailAsset,
    compile_email_page_with_lang,
};

use super::options::RenderOptions;
use crate::assets::{
    build_asset_provider_with_imports, disk_diagnostics_with_imports, resolve_text_sources,
};
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::{ImportFiles, LoadedImportGraph};
use crate::prepare::{
    ResolvedParts, govern_compile_diagnostics, resolve_page_index, resolve_parts,
};

/// A compiled HTML + plain-text email bundle with inline CID attachments.
#[derive(Debug)]
pub struct EmailArtifact {
    /// Compiled responsive HTML document bytes.
    pub html: Vec<u8>,
    /// Deterministic plain-text companion bytes.
    pub text: Vec<u8>,
    /// Inline MIME attachments referenced as `cid:<cid>` in `html`.
    pub attachments: Vec<EmailAttachment>,
    /// All diagnostics emitted during validation, preparation, and email compile.
    pub diagnostics: Vec<Diagnostic>,
    /// Files of the composition imports, for locating diagnostic spans.
    pub import_files: ImportFiles,
}

/// Compile 1-based `page` (default `1`) of `src` into a responsive HTML email
/// and deterministic plain-text companion.
///
/// Applies `resolve_text_sources`, `DataContext` (including `TableRow.repeat`),
/// `token_overrides`, `defaults::lower`, and diagnostic policy governance.
///
/// # Errors
///
/// A config or parse error, validation errors, an out-of-range page, a locked
/// asset failure, or any Error diagnostic after policy governance (exit 2).
pub fn render_email(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
) -> Result<EmailArtifact, PipelineError> {
    let watch = super::guard::LimitWatch::start(host, opts.limits)?;
    let stop = || watch.is_expired();
    let budget = watch.make_budget(&stop);
    let ResolvedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
        has_text_sources,
    } = resolve_parts(
        host,
        src,
        opts.parsed,
        project_dir,
        opts.flags,
        opts.prepared,
    )?;
    let import_files = import_files.into_owned();

    if has_text_sources {
        resolve_text_sources(host.fs, doc.to_mut(), project_dir, &mut diagnostics);
    }
    diagnostics.extend(import_diagnostics.iter().cloned());

    let assets = match project_dir {
        Some(dir) => build_asset_provider_with_imports(host.fs, &doc, dir, &imports, opts.locked)
            .map_err(|e| e.with_import_files(import_files.clone()))?,
        None => BytesAssetProvider::new(),
    };
    diagnostics.extend(disk_diagnostics_with_imports(
        host.fs,
        &doc,
        project_dir,
        &imports,
    ));

    let scene_imports = imports.to_scene_graph();
    let prep = DocumentPrep::new_with_budget(
        &doc,
        opts.data,
        Some(&scene_imports),
        opts.token_overrides,
        opts.data_mode,
        opts.link_policy,
        &budget,
    );
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let page_index = resolve_email_page_index(prep.document(), page, &import_files)?;

    diagnostics.extend(govern_compile_diagnostics(
        prep.shared_diagnostics().to_vec(),
        &policy,
    ));

    let validated_lang = match opts.lang {
        Some(tag) => Some(zenith_core::validate_bcp47(tag).map_err(|reason| {
            PipelineError::new(
                "render.invalid_language",
                format!("invalid BCP 47 language tag: {reason}"),
                2,
            )
            .with_import_files(import_files.clone())
        })?),
        None => None,
    };

    let preloaded = preload_email_assets(prep.document(), &imports, &assets);
    let output = compile_email_page_with_lang(
        prep.document(),
        prep.resolved(),
        &preloaded,
        EmailCompileOptions {
            page_index,
            ..EmailCompileOptions::default()
        },
        validated_lang.as_deref(),
        opts.direction,
    );
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let email_diags: Vec<Diagnostic> = if opts.data_mode == zenith_core::DataMode::Delivery {
        output
            .diagnostics
            .into_iter()
            .map(|d| {
                if d.code == "email.unsupported_node" {
                    Diagnostic::error(
                        "email.delivery_unsupported_node",
                        d.message,
                        d.span,
                        d.subject_id,
                    )
                } else {
                    d
                }
            })
            .collect()
    } else {
        output.diagnostics
    };
    diagnostics.extend(govern_compile_diagnostics(email_diags, &policy));
    let diagnostics = Diagnostic::dedup(diagnostics);

    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    let html = output.html.into_bytes();
    let text = output.text.into_bytes();
    watch
        .charge_output(&budget, html.len().saturating_add(text.len()))
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    Ok(EmailArtifact {
        html,
        text,
        attachments: output.attachments,
        diagnostics,
        import_files,
    })
}

fn resolve_email_page_index(
    doc: &Document,
    page: Option<usize>,
    import_files: &ImportFiles,
) -> Result<usize, PipelineError> {
    if page.is_none() && doc.body.pages.is_empty() {
        return Err(PipelineError::new(
            "render.no_pages",
            "document has no pages to export; add a page node",
            2,
        )
        .with_import_files(import_files.clone()));
    }
    resolve_page_index(doc, page.unwrap_or(1))
        .map_err(|e| e.with_import_files(import_files.clone()))
}

fn preload_email_assets(
    doc: &Document,
    imports: &LoadedImportGraph,
    assets: &BytesAssetProvider,
) -> BTreeMap<String, PreloadedEmailAsset> {
    let mut out = BTreeMap::new();
    collect_doc_assets(doc, "", assets, &mut out);
    for (import_id, imported, _) in imports.documents_with_dirs() {
        collect_doc_assets(imported, &format!("{import_id}/"), assets, &mut out);
    }
    out
}

fn collect_doc_assets(
    doc: &Document,
    prefix: &str,
    assets: &BytesAssetProvider,
    out: &mut BTreeMap<String, PreloadedEmailAsset>,
) {
    for decl in &doc.assets.assets {
        match decl.kind {
            AssetKind::Image | AssetKind::Svg => {}
            AssetKind::Font | AssetKind::Unknown(_) => continue,
        }
        let id = format!("{prefix}{}", decl.id);
        let Some(data) = assets.by_id(&id) else {
            continue;
        };
        let mime = detect_mime(&data.kind, &decl.src, &data.bytes);
        let (width, height) = detect_dimensions(&data.kind, &data.bytes);
        out.insert(
            id,
            PreloadedEmailAsset {
                mime,
                bytes: data.bytes,
                width,
                height,
            },
        );
    }
}

fn detect_mime(kind: &AssetKind, src: &str, bytes: &[u8]) -> String {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return "image/png".to_owned();
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "image/jpeg".to_owned();
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif".to_owned();
    }
    if bytes.get(..4) == Some(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return "image/webp".to_owned();
    }
    match kind {
        AssetKind::Svg => return "image/svg+xml".to_owned(),
        AssetKind::Image | AssetKind::Font | AssetKind::Unknown(_) => {}
    }
    let ext = Path::new(src)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "image/png".to_owned(),
        Some("jpg" | "jpeg") => "image/jpeg".to_owned(),
        Some("gif") => "image/gif".to_owned(),
        Some("webp") => "image/webp".to_owned(),
        Some("svg") => "image/svg+xml".to_owned(),
        _ => "application/octet-stream".to_owned(),
    }
}

fn detect_dimensions(kind: &AssetKind, bytes: &[u8]) -> (Option<u32>, Option<u32>) {
    if let Ok(sz) = imagesize::blob_size(bytes)
        && sz.width > 0
        && sz.height > 0
    {
        return (u32::try_from(sz.width).ok(), u32::try_from(sz.height).ok());
    }
    if let Some((w, h)) = zenith_render::asset_intrinsic_size(kind, bytes) {
        return dimensions_from_intrinsic(w, h);
    }
    (None, None)
}

fn dimensions_from_intrinsic(w: f64, h: f64) -> (Option<u32>, Option<u32>) {
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return (None, None);
    }
    let to_u32 = |v: f64| -> Option<u32> {
        let rounded = v.round();
        (1.0..=f64::from(u32::MAX))
            .contains(&rounded)
            .then_some(rounded as u32)
    };
    (to_u32(w), to_u32(h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{MemFs, NoConfig};
    use zenith_core::DataContext;

    const EMAIL_PIPELINE_SRC: &str = r##"zenith version=1 {
  project id="proj.email" name="Order Receipt"
  assets {
    asset id="logo" kind="image" src="logo.png"
  }
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#f8fafc"
    token id="color.ink" type="color" value="#0f172a"
    token id="color.accent" type="color" value="#2563eb"
    token id="space.md" type="dimension" value=(px)16
  }
  styles {
    style id="body.text" { fill (token)"color.ink" }
  }
  defaults {
    text style="body.text"
  }
  document id="doc.email" title="Receipt" {
    page id="page.1" w=(px)600 h=(px)800 background=(token)"color.bg" {
      frame id="card" x=(px)0 y=(px)0 w=(px)600 layout="column" padding=(token)"space.md" gap=(token)"space.md" {
        image id="img.logo" asset="logo" w=(px)120 h=(px)40 name="Acme Logo"
        text id="greeting" {
          span "Hello, "
          span "Customer" data-ref="customer_name"
        }
        table id="items" header-rows=1 cell-padding=(token)"space.md" {
          column width=(px)360
          column width=(px)120
          row {
            cell { text id="h.item" { span "Item" } }
            cell { text id="h.price" { span "Price" } }
          }
          row repeat="items" {
            cell { text id="r.item" { span "Fallback" data-ref="item.name" } }
            cell { text id="r.price" { span "$0" data-ref="item.price" } }
          }
        }
      }
    }
  }
}"##;

    fn tiny_png_1x1() -> Vec<u8> {
        vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x60, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0xE5, 0x27, 0xDE, 0xFC, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ]
    }

    #[test]
    fn render_email_applies_data_repeat_token_overrides_and_cid_assets() {
        let mut fs = MemFs::new();
        fs.insert("/proj/logo.png", tiny_png_1x1());
        let cfg = NoConfig;
        let host = Host::new(&fs, &cfg);
        let flags = crate::PolicyFlags::default();

        let mut data = DataContext::default().with_rows(
            "items",
            vec![
                BTreeMap::from([
                    ("name".to_owned(), "Widget A".to_owned()),
                    ("price".to_owned(), "$10".to_owned()),
                ]),
                BTreeMap::from([
                    ("name".to_owned(), "Widget B".to_owned()),
                    ("price".to_owned(), "$25".to_owned()),
                ]),
            ],
        );
        data.fields
            .insert("customer_name".to_owned(), "Ada Lovelace".to_owned());

        let overrides = BTreeMap::from([("color.bg".to_owned(), "#eef2ff".to_owned())]);
        let opts = RenderOptions::new(&flags)
            .with_data(Some(&data))
            .with_token_overrides(Some(&overrides));

        let a1 = render_email(
            host,
            EMAIL_PIPELINE_SRC,
            Some(Path::new("/proj")),
            None,
            opts,
        )
        .expect("render_email succeeds");
        let a2 = render_email(
            host,
            EMAIL_PIPELINE_SRC,
            Some(Path::new("/proj")),
            None,
            opts,
        )
        .expect("second render_email succeeds");

        assert_eq!(a1.html, a2.html, "email HTML must be deterministic");
        assert_eq!(a1.text, a2.text, "email text must be deterministic");
        assert_eq!(a1.attachments.len(), 1);
        assert_eq!(a1.attachments[0].cid, "logo");
        assert_eq!(a1.attachments[0].mime, "image/png");

        let html = String::from_utf8(a1.html).expect("utf8 html");
        let text = String::from_utf8(a1.text).expect("utf8 text");

        assert!(html.contains("#eef2ff"), "token override color.bg applied");
        assert!(
            html.contains("color:#0f172a"),
            "defaults::lower applied body.text fill"
        );
        assert!(html.contains("src=\"cid:logo\""));
        assert!(html.contains("Ada Lovelace"));
        assert!(html.contains("Widget A"));
        assert!(html.contains("$25"));

        assert!(text.contains("Hello, Ada Lovelace"));
        assert!(text.contains("Item | Price"));
        assert!(text.contains("Widget A | $10"));
        assert!(text.contains("Widget B | $25"));
    }

    #[test]
    fn render_email_empty_document_returns_no_pages() {
        let empty = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="doc.empty" title="Empty" {}
}"##;
        let doc = crate::prepare::parse(empty).expect("parse empty doc");
        let err = resolve_email_page_index(&doc, None, &ImportFiles::default())
            .expect_err("empty document without --page must return render.no_pages");
        assert_eq!(err.exit_code, 2);
        assert_eq!(err.diagnostics.len(), 1);
        assert_eq!(err.diagnostics[0].code, "render.no_pages");

        let out_of_range = resolve_email_page_index(&doc, Some(1), &ImportFiles::default())
            .expect_err("explicit --page 1 on empty document must return page_out_of_range");
        assert_eq!(out_of_range.diagnostics[0].code, "render.page_out_of_range");
    }

    #[test]
    fn detect_dimensions_guards_non_finite_and_non_positive() {
        assert_eq!(dimensions_from_intrinsic(f64::NAN, 10.0), (None, None));
        assert_eq!(dimensions_from_intrinsic(10.0, f64::INFINITY), (None, None));
        assert_eq!(dimensions_from_intrinsic(-1.0, 10.0), (None, None));
        assert_eq!(dimensions_from_intrinsic(0.0, 10.0), (None, None));
        assert_eq!(dimensions_from_intrinsic(0.4, 10.0), (None, Some(10)));
        assert_eq!(
            dimensions_from_intrinsic(f64::from(u32::MAX) + 1.0, 10.0),
            (None, Some(10))
        );
        assert_eq!(
            dimensions_from_intrinsic(120.4, 40.6),
            (Some(120), Some(41))
        );
        assert_eq!(
            detect_dimensions(
                &AssetKind::Svg,
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="20"/>"#
            ),
            (None, None)
        );
        assert_eq!(
            detect_dimensions(
                &AssetKind::Svg,
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24"/>"#
            ),
            (Some(48), Some(24))
        );
    }
}
