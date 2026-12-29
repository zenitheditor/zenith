//! Strict PDF entry points and ordered raster fallback diagnostics.

use std::path::Path;

use zenith_core::{BytesAssetProvider, Diagnostic};
use zenith_render::{PdfExportOptions, PdfRasterizedRegion};
use zenith_scene::{DocumentPrep, PageCompiler};

use super::compile::{compile_local_for_render, compile_local_for_render_with_options};
use super::options::RenderOptions;
use super::scale::check_vector_raster_scale;
use crate::assets::{
    build_asset_provider_with_imports, build_font_provider_with_imports,
    disk_diagnostics_with_imports, image_sizes, resolve_text_sources,
};
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::ImportFiles;
use crate::io::map_slice;
use crate::prepare::{
    ResolvedParts, govern_compile_diagnostics, resolve_page_index, resolve_parts,
};

/// PDF bytes and export diagnostics. Page numbers refer to the source
/// document.
#[derive(Debug)]
pub struct PdfArtifact {
    /// The PDF bytes.
    pub pdf: Vec<u8>,
    /// Command ranges rasterized because PDF output cannot express them.
    pub rasterized_regions: Vec<PdfRasterizedRegion>,
    /// Every diagnostic of the export.
    pub diagnostics: Vec<Diagnostic>,
    /// Files of the composition imports, for locating diagnostic spans.
    pub import_files: ImportFiles,
}

/// Export 1-based `page` of `src` through the strict PDF renderer.
///
/// # Errors
///
/// An invalid `opts.raster_scale`, a config or parse error, validation
/// errors, an out-of-range page, a locked asset failure, any Error
/// diagnostic from compile or export (exit 2), or a PDF export error.
pub fn render_pdf(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: usize,
    opts: RenderOptions<'_>,
) -> Result<PdfArtifact, PipelineError> {
    render_pages(host, src, project_dir, Some(page), opts)
}

/// Export every page of `src` into one strict PDF.
///
/// # Errors
///
/// As [`render_pdf`], plus `render.no_pages` for an empty document.
pub fn render_pdf_pages(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    opts: RenderOptions<'_>,
) -> Result<PdfArtifact, PipelineError> {
    render_pages(host, src, project_dir, None, opts)
}

fn render_pages(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
) -> Result<PdfArtifact, PipelineError> {
    let watch = super::guard::LimitWatch::start(host, opts.limits)?;
    let stop = || watch.is_expired();
    let budget = watch.make_budget(&stop);
    check_vector_raster_scale(opts.raster_scale)?;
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
    if let Some(bleed_px) = opts.bleed_px {
        let dim = zenith_core::Dimension {
            value: bleed_px,
            unit: zenith_core::Unit::Px,
        };
        for p in &mut doc.to_mut().body.pages {
            p.bleed = Some(dim.clone());
        }
    }
    if has_text_sources {
        resolve_text_sources(host.fs, doc.to_mut(), project_dir, &mut diagnostics);
    }
    diagnostics.extend(import_diagnostics.iter().cloned());
    let fonts = build_font_provider_with_imports(host, &doc, project_dir, &imports, opts.locked)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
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
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let img_sizes = image_sizes(&doc, Some(&imports), &assets);
    watch
        .charge_image_sizes(&budget, &img_sizes)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let scene_imports = imports.to_scene_graph();
    let prep = DocumentPrep::new_with_budget(
        &doc,
        opts.data,
        Some(&scene_imports),
        opts.token_overrides,
        opts.data_mode,
        opts.link_policy,
        &budget,
    )
    .with_image_sizes(img_sizes);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let compiler = PageCompiler::new(&prep, &fonts);
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let indices = match page {
        Some(page) => vec![
            resolve_page_index(compiler.document(), page)
                .map_err(|e| e.with_import_files(import_files.clone()))?,
        ],
        None => {
            let page_count = compiler.page_count();
            if page_count == 0 {
                return Err(PipelineError::new(
                    "render.no_pages",
                    "document has no pages to export; add a page node",
                    2,
                )
                .with_import_files(import_files));
            }
            (0..page_count).collect()
        }
    };
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));
    let (compiled, job_source_pages) = if opts.expand_steps {
        let mut jobs: Vec<(usize, Option<zenith_motion::MotionQuery>)> = Vec::new();
        for &index in &indices {
            let max_step = compiler
                .document()
                .body
                .pages
                .get(index)
                .map(|p| zenith_motion::compile_page_motion(p, prep.resolved()).max_step)
                .unwrap_or(0);
            if max_step == 0 {
                jobs.push((index, None));
            } else {
                for step in 0..=max_step {
                    jobs.push((index, Some(zenith_motion::MotionQuery::Step(step))));
                }
            }
        }
        watch
            .check_pages(jobs.len())
            .map_err(|e| e.with_import_files(import_files.clone()))?;
        let source_pages: Vec<usize> = jobs.iter().map(|&(idx, _)| idx + 1).collect();
        let results = map_slice(host.runner, &jobs, |&(index, motion_query)| {
            if !budget.proceed() {
                return None;
            }
            let res = compile_local_for_render_with_options(
                compiler.document(),
                &compiler,
                index,
                opts,
                zenith_scene::CompileOptions {
                    emit_node_groups: false,
                    motion_query,
                },
            );
            if !budget.charge(res.scene.estimated_bytes()) {
                return None;
            }
            Some(res)
        });
        (results, source_pages)
    } else {
        watch
            .check_pages(indices.len())
            .map_err(|e| e.with_import_files(import_files.clone()))?;
        let source_pages: Vec<usize> = indices.iter().map(|&idx| idx + 1).collect();
        let results = map_slice(host.runner, &indices, |&index| {
            if !budget.proceed() {
                return None;
            }
            let res = compile_local_for_render(compiler.document(), &compiler, index, opts);
            if !budget.charge(res.scene.estimated_bytes()) {
                return None;
            }
            Some(res)
        });
        (results, source_pages)
    };
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let mut scenes = Vec::with_capacity(compiled.len());
    for maybe_result in compiled {
        let Some(result) = maybe_result else {
            return Err(watch
                .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time))
                .with_import_files(import_files));
        };
        diagnostics.extend(govern_compile_diagnostics(result.diagnostics, &policy));
        scenes.push(result.scene);
    }
    crate::prepare::elevate_delivery_diagnostics(&mut diagnostics, opts.data_mode);
    crate::prepare::elevate_page_field_overflow(
        compiler.document(),
        &mut diagnostics,
        opts.data_mode,
    );
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }
    let scenes = match opts.impose {
        Some(impose) => super::impose::impose_scenes(&scenes, impose)
            .map_err(|e| e.with_import_files(import_files.clone()))?,
        None => scenes,
    };
    let mut output = zenith_render::render_pdf_multi_report_with_budget(
        &scenes,
        &fonts,
        &assets,
        PdfExportOptions {
            subset: opts.subset,
            raster_scale: opts.raster_scale,
            cmyk: opts
                .cmyk
                .unwrap_or_else(|| doc.colorspace.as_deref() == Some("cmyk")),
            icc_profile: opts.icc_profile.map(<[u8]>::to_vec),
            metadata: {
                let validated_lang = match opts.lang.or(doc.locale.as_deref()) {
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
                match (opts.pdf_metadata.cloned(), validated_lang) {
                    (Some(mut m), Some(lang)) => {
                        m.lang = Some(lang);
                        Some(m)
                    }
                    (None, Some(lang)) => Some(zenith_render::PdfMetadata {
                        lang: Some(lang),
                        ..zenith_render::PdfMetadata::default()
                    }),
                    (m, None) => m,
                }
            },
        },
        &budget,
    )
    .map_err(|e| {
        if e.is_budget_exceeded() || budget.tripped().is_some() {
            return watch
                .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time))
                .with_import_files(import_files.clone());
        }
        let mut all = std::mem::take(&mut diagnostics);
        let context = page.map_or_else(
            || "PDF export failed".to_owned(),
            |page| format!("PDF export failed on document page {page} (export page 1)"),
        );
        all.push(Diagnostic::error(
            "render.pdf_failed",
            format!("{context}: {e}; check page resources and scene commands"),
            None,
            None,
        ));
        PipelineError::blocked(all, 2).with_import_files(import_files.clone())
    })?;
    watch
        .check_budget(&budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    watch
        .charge_output(&budget, output.bytes.len())
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    if opts.impose.is_none() {
        for region in &mut output.rasterized_regions {
            if let Some(&source_page) = region
                .page
                .checked_sub(1)
                .and_then(|n| job_source_pages.get(n))
            {
                region.page = source_page;
            }
        }
    }
    diagnostics.extend(govern_compile_diagnostics(
        pdf_rasterization_diagnostics(&output.rasterized_regions),
        &policy,
    ));
    let diagnostics = Diagnostic::dedup(diagnostics);
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }
    Ok(PdfArtifact {
        pdf: output.bytes,
        rasterized_regions: output.rasterized_regions,
        diagnostics,
        import_files,
    })
}

/// One `render.pdf_rasterized` advisory per rasterized command range, in
/// order. `region.page` is a source document page.
#[must_use]
pub fn pdf_rasterization_diagnostics(regions: &[PdfRasterizedRegion]) -> Vec<Diagnostic> {
    regions
        .iter()
        .map(|region| {
            Diagnostic::advisory(
                "render.pdf_rasterized",
                format!(
                    "page {}: commands [{}..{}) rasterized: {:?}; text and links in this range lose selection and click targets",
                    region.page, region.command_start, region.command_end, region.reason
                ),
                None,
                None,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::PolicyFlags;
    use crate::{Host, MemFs, NoConfig};

    #[test]
    fn bleed_px_override_emits_distinct_trim_and_bleed_boxes() {
        let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="c.bg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" title="D" {
    page id="page.1" w=(mm)210 h=(mm)297 background=(token)"c.bg" {}
  }
}"##;
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let bleed_3mm = 3.0 * 96.0 / 25.4;
        let out = render_pdf_pages(
            host,
            src,
            None,
            RenderOptions::new(&flags).with_bleed_px(Some(bleed_3mm)),
        )
        .expect("render with bleed override");
        let text = String::from_utf8_lossy(&out.pdf);
        assert!(text.contains("/TrimBox"), "expected /TrimBox in PDF");
        assert!(text.contains("/BleedBox"), "expected /BleedBox in PDF");
        assert!(
            !text.contains("/TrimBox [0 0 "),
            "expected inset /TrimBox when bleed_px > 0"
        );
    }

    #[test]
    fn render_pdf_token_overrides_changes_output_deterministically_and_empty_is_identical() {
        let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="c.bg" type="color" value="#ffffff"
  }
  styles {}
  document id="d" title="D" {
    page id="page.1" w=(mm)210 h=(mm)297 background=(token)"c.bg" {}
  }
}"##;
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();

        let baseline =
            render_pdf_pages(host, src, None, RenderOptions::new(&flags)).expect("baseline render");

        let empty = std::collections::BTreeMap::new();
        let with_empty = render_pdf_pages(
            host,
            src,
            None,
            RenderOptions::new(&flags).with_token_overrides(Some(&empty)),
        )
        .expect("empty override render");
        assert_eq!(baseline.pdf, with_empty.pdf);

        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("c.bg".to_string(), "#112233".to_string());
        let first = render_pdf_pages(
            host,
            src,
            None,
            RenderOptions::new(&flags).with_token_overrides(Some(&overrides)),
        )
        .expect("override render 1");
        let second = render_pdf_pages(
            host,
            src,
            None,
            RenderOptions::new(&flags).with_token_overrides(Some(&overrides)),
        )
        .expect("override render 2");

        assert_eq!(first.pdf, second.pdf);
        assert_ne!(baseline.pdf, first.pdf);
    }

    #[test]
    fn paginated_table_renders_multipage_pdf_and_continuation_page_selection() {
        let src = r##"zenith version=1 {
  project id="p" name="P"
  tokens format="zenith-token-v1" {
    token id="c.ink" type="color" value="#000000"
    token id="s.zero" type="dimension" value=(px)0
  }
  styles {}
  document id="d" title="D" {
    page id="page.1" w=(px)400 h=(px)400 {
      table id="tbl" x=(px)20 y=(px)20 w=(px)360 h=(px)70 header-rows=1 paginate=#true cell-padding=(token)"s.zero" gap=(token)"s.zero" {
        column
        row { cell { text id="h" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "HEAD" } } }
        row { cell { text id="b1" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "row-1" } } }
        row { cell { text id="b2" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "row-2" } } }
        row { cell { text id="b3" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "row-3" } } }
        row { cell { text id="b4" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "row-4" } } }
        row { cell { text id="b5" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "row-5" } } }
        row { cell { text id="b6" x=(px)0 y=(px)0 fill=(token)"c.ink" { span "row-6" } } }
      }
    }
  }
}"##;
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();

        let all = render_pdf_pages(host, src, None, RenderOptions::new(&flags))
            .expect("paginated render_pdf_pages must succeed");
        assert!(all.pdf.starts_with(b"%PDF-"));
        let all_text = String::from_utf8_lossy(&all.pdf);
        assert!(
            all_text.contains("/Count 3"),
            "expected 3-page PDF from 1-page paginated template"
        );

        let page2 = render_pdf(host, src, None, 2, RenderOptions::new(&flags))
            .expect("render_pdf page=2 on paginated template must succeed");
        assert!(page2.pdf.starts_with(b"%PDF-"));
        let page2_text = String::from_utf8_lossy(&page2.pdf);
        assert!(
            page2_text.contains("/Count 1"),
            "expected valid 1-page continuation PDF for page=2"
        );
    }

    #[test]
    fn pdf_metadata_wired_through_render_options() {
        let src = r##"zenith version=1 {
  project id="proj.meta" name="Meta"
  tokens format="zenith-token-v1" {
    token id="c.bg" type="color" value="#ff0000"
  }
  styles {}
  document id="d" title="Meta" {
    page id="p1" w=(px)200 h=(px)200 {
      rect id="r1" x=(px)0 y=(px)0 w=(px)100 h=(px)100 fill=(token)"c.bg"
    }
  }
}"##;
        let fs = MemFs::new();
        let host = Host::new(&fs, &NoConfig);
        let flags = PolicyFlags::default();
        let meta = crate::PdfMetadata {
            title: Some("Pipeline Title".to_owned()),
            author: Some("Pipeline Author".to_owned()),
            subject: None,
            creator: None,
            lang: None,
        };
        let opts = RenderOptions::new(&flags).with_pdf_metadata(Some(&meta));
        let artifact = render_pdf(host, src, None, 1, opts).expect("render_pdf must succeed");
        let text = String::from_utf8_lossy(&artifact.pdf);
        assert!(text.contains("/Title (Pipeline Title)"));
        assert!(text.contains("/Author (Pipeline Author)"));
        assert!(!text.contains("/CreationDate"));
    }
}
