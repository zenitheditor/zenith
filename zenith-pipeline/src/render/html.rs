//! Single-file offline HTML presenter export.

use std::path::Path;

use zenith_core::{BytesAssetProvider, Diagnostic};
use zenith_render::{
    HtmlDeckOptions, HtmlSlide, SvgOptions, render_html_deck, render_svg_with_prefix,
};
use zenith_scene::{CompileOptions, DocumentPrep, PageCompiler};

use super::compile::compile_local_for_render_with_options;
use super::options::RenderOptions;
use super::scale::check_vector_raster_scale;
use super::svg::rasterization_diagnostics;
use crate::assets::{
    build_asset_provider_with_imports, build_font_provider_with_imports,
    disk_diagnostics_with_imports, image_sizes, resolve_text_sources,
};
use crate::error::PipelineError;
use crate::host::Host;
use crate::imports::ImportFiles;
use crate::io::map_slice;
use crate::prepare::{
    ValidatedParts, govern_compile_diagnostics, parse_validate_with, resolve_page_index,
};

/// A self-contained single-file HTML presentation deck.
#[derive(Debug)]
pub struct HtmlArtifact {
    /// Complete UTF-8 HTML document bytes.
    pub html: Vec<u8>,
    /// Number of slides included in the deck.
    pub pages: usize,
    /// Every diagnostic of the export.
    pub diagnostics: Vec<Diagnostic>,
    /// Files of the composition imports, for locating diagnostic spans.
    pub import_files: ImportFiles,
}

/// Export all pages (or 1-based `page` when `Some`) of `src` as a
/// zero-dependency single-file HTML presenter deck.
///
/// Each page's inline SVG uses a unique `<defs>` ID prefix (`p{index}_`) and
/// wraps each authored node in `<g data-zen-id="…">`.
///
/// # Errors
///
/// An invalid `opts.raster_scale`, a config or parse error, validation errors,
/// an out-of-range page, a locked asset failure, any Error diagnostic from
/// compile or export (exit 2), or an HTML/SVG export error.
pub fn render_html(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    page: Option<usize>,
    opts: RenderOptions<'_>,
) -> Result<HtmlArtifact, PipelineError> {
    check_vector_raster_scale(opts.raster_scale)?;
    let ValidatedParts {
        mut doc,
        policy,
        imports,
        mut diagnostics,
        import_diagnostics,
        import_files,
    } = parse_validate_with(host, src, opts.parsed, project_dir, opts.flags)?.into_parts();

    let indices: Vec<usize> = match page {
        Some(page) => vec![
            resolve_page_index(&doc, page)
                .map_err(|e| e.with_import_files(import_files.clone()))?,
        ],
        None => {
            if doc.body.pages.is_empty() {
                return Err(PipelineError::new(
                    "render.no_pages",
                    "document has no pages to export; add a page node",
                    2,
                )
                .with_import_files(import_files));
            }
            (0..doc.body.pages.len()).collect()
        }
    };

    resolve_text_sources(host.fs, &mut doc, project_dir, &mut diagnostics);
    diagnostics.extend(import_diagnostics);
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

    let scene_imports = imports.to_scene_graph();
    let prep = DocumentPrep::new(&doc, opts.data, Some(&scene_imports))
        .with_image_sizes(image_sizes(&doc, Some(&imports), &assets));
    let compiler = PageCompiler::new(&prep, &fonts);
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));

    let compile_opts = CompileOptions {
        emit_node_groups: true,
    };
    let mut compiled = map_slice(host.runner, &indices, |&index| {
        compile_local_for_render_with_options(&doc, &compiler, index, opts, compile_opts)
    });
    for result in &mut compiled {
        diagnostics.extend(govern_compile_diagnostics(
            std::mem::take(&mut result.diagnostics),
            &policy,
        ));
    }
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    struct OwnedSlide {
        page_id: String,
        width: f64,
        height: f64,
        svg: String,
    }

    let mut owned_slides = Vec::with_capacity(indices.len());
    for (result, index) in compiled.into_iter().zip(&indices) {
        let page_num = index + 1;
        let prefix = format!("p{index}_");
        let output = render_svg_with_prefix(
            &result.scene,
            &fonts,
            &assets,
            SvgOptions {
                raster_scale: opts.raster_scale,
            },
            &prefix,
        )
        .map_err(|e| {
            let mut all = std::mem::take(&mut diagnostics);
            all.push(Diagnostic::error(
                "render.html_failed",
                format!(
                    "HTML export failed on page {page_num}: {e}; check page resources and scene commands"
                ),
                None,
                None,
            ));
            PipelineError::blocked(all, 2).with_import_files(import_files.clone())
        })?;
        diagnostics.extend(govern_compile_diagnostics(
            rasterization_diagnostics(&output.rasterized_regions, page_num),
            &policy,
        ));
        let svg = String::from_utf8(output.bytes).map_err(|e| {
            PipelineError::new(
                "render.html_failed",
                format!("HTML export produced non-UTF-8 SVG on page {page_num}: {e}"),
                2,
            )
            .with_import_files(import_files.clone())
        })?;
        let page_id = doc
            .body
            .pages
            .get(*index)
            .map_or_else(|| format!("page.{page_num}"), |p| p.id.clone());
        owned_slides.push(OwnedSlide {
            page_id,
            width: result.scene.width,
            height: result.scene.height,
            svg,
        });
    }

    let diagnostics = Diagnostic::dedup(diagnostics);
    if Diagnostic::has_errors(&diagnostics) {
        return Err(PipelineError::blocked(diagnostics, 2).with_import_files(import_files));
    }

    let slides: Vec<HtmlSlide<'_>> = owned_slides
        .iter()
        .map(|s| HtmlSlide {
            page_id: &s.page_id,
            width: s.width,
            height: s.height,
            svg: &s.svg,
            notes: None,
            motion_json: None,
        })
        .collect();

    let title = doc
        .project
        .as_ref()
        .map(|p| p.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("Zenith Presentation")
        .to_owned();
    let html = render_html_deck(
        &slides,
        &HtmlDeckOptions {
            title,
            auto_advance_ms: None,
            loop_deck: false,
        },
    )
    .map_err(|e| {
        PipelineError::new("render.html_failed", format!("HTML export failed: {e}"), 2)
            .with_import_files(import_files.clone())
    })?;

    Ok(HtmlArtifact {
        html,
        pages: slides.len(),
        diagnostics,
        import_files,
    })
}
