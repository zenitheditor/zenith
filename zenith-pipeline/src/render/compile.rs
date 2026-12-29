//! Page compile shared by every entry point, and [`compile_pages`]: compiled
//! scenes (and optional node boxes) without raster.

use std::collections::BTreeMap;
use std::path::Path;

use zenith_core::{BytesAssetProvider, BytesFontProvider, Diagnostic, Document, Page};
use zenith_scene::{
    CompileOptions, CompileResult, CompiledBox, DocumentPrep, PageCompiler, Scene,
    append_construction_overlay,
};

use super::options::RenderOptions;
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

/// Compile `page_index` with the document diagnostics, then append the
/// construction overlay when `opts` asks for it.
pub(crate) fn compile_for_render(
    doc: &Document,
    compiler: &PageCompiler<'_, BytesFontProvider>,
    page_index: usize,
    opts: RenderOptions<'_>,
) -> CompileResult {
    with_overlay(doc, compiler.compile_page(page_index), page_index, opts)
}

/// [`compile_for_render`] with only the page's own diagnostics. Multi-page
/// paths read [`PageCompiler::document_diagnostics`] once instead.
pub(crate) fn compile_local_for_render(
    doc: &Document,
    compiler: &PageCompiler<'_, BytesFontProvider>,
    page_index: usize,
    opts: RenderOptions<'_>,
) -> CompileResult {
    with_overlay(
        doc,
        compiler.compile_page_local(page_index),
        page_index,
        opts,
    )
}

/// [`compile_local_for_render`] with explicit [`CompileOptions`].
pub(crate) fn compile_local_for_render_with_options(
    doc: &Document,
    compiler: &PageCompiler<'_, BytesFontProvider>,
    page_index: usize,
    opts: RenderOptions<'_>,
    compile_opts: CompileOptions,
) -> CompileResult {
    with_overlay(
        doc,
        compiler.compile_page_local_with_options(page_index, compile_opts),
        page_index,
        opts,
    )
}

fn with_overlay(
    doc: &Document,
    mut compile_result: CompileResult,
    page_index: usize,
    opts: RenderOptions<'_>,
) -> CompileResult {
    if opts.construction_overlay
        && let Some(page) = doc.body.pages.get(page_index)
    {
        append_construction_overlay(&mut compile_result.scene, page);
    }
    compile_result
}

/// Which pages a multi-page call covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSelection {
    /// Every page, in document order.
    All,
    /// One 1-based page number.
    One(usize),
}

/// One compiled page.
#[derive(Debug)]
pub struct CompiledPage {
    /// The 1-based page number.
    pub page: usize,
    /// The prepared page AST (after pagination and data expansion).
    pub ast: Page,
    /// The compiled scene, construction overlay included when asked.
    pub scene: Scene,
    /// The final geometry of every compiled node, by id (see
    /// [`PageCompiler::compile_page_with_boxes`]), when boxes were asked for.
    pub boxes: Option<BTreeMap<String, CompiledBox>>,
}

/// Compiled pages plus everything a raster or vector backend needs.
#[derive(Debug)]
pub struct CompiledPages {
    /// One entry per selected page, in selection order.
    pub pages: Vec<CompiledPage>,
    /// The number of pages in the document.
    pub page_count: usize,
    /// Validation diagnostics, text-source, import, and disk diagnostics,
    /// document diagnostics once, then each page's own, in page order.
    /// Repeats are removed.
    pub diagnostics: Vec<Diagnostic>,
    /// Files of the composition imports, for locating diagnostic spans.
    pub import_files: ImportFiles,
    /// The font provider the pages compiled with.
    pub fonts: BytesFontProvider,
    /// The image and SVG assets the pages reference.
    pub assets: BytesAssetProvider,
}

/// Parse, validate, and compile the `selection` of pages of `src`, without
/// raster.
///
/// Pages compile through `host.runner`; results stay in page order. With
/// `boxes`, each page also records its node boxes (page lint stays on, so
/// diagnostics match a render).
///
/// # Errors
///
/// Parse failure (exit 2), validation errors (exit 1), an empty document or
/// out-of-range page (exit 2), or an asset or font failure (exit 2).
pub fn compile_pages(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    selection: PageSelection,
    opts: RenderOptions<'_>,
    boxes: bool,
) -> Result<CompiledPages, PipelineError> {
    let watch = super::guard::LimitWatch::start(host, opts.limits)?;
    let stop = || watch.is_expired();
    let budget = watch.make_budget(&stop);
    compile_pages_with_budget(
        host,
        src,
        project_dir,
        selection,
        opts,
        boxes,
        (&watch, &budget),
    )
}

pub(crate) fn compile_pages_with_budget(
    host: Host<'_>,
    src: &str,
    project_dir: Option<&Path>,
    selection: PageSelection,
    opts: RenderOptions<'_>,
    boxes: bool,
    (watch, budget): (
        &super::guard::LimitWatch<'_>,
        &zenith_core::RenderBudget<'_>,
    ),
) -> Result<CompiledPages, PipelineError> {
    let ResolvedParts {
        mut doc,
        policy,
        imports,
        diagnostics: validation,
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
    watch
        .check_budget(budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let scene_imports = imports.to_scene_graph();
    let mut diagnostics: Vec<Diagnostic> = validation;
    if has_text_sources {
        resolve_text_sources(host.fs, doc.to_mut(), project_dir, &mut diagnostics);
    }
    let fonts = build_font_provider_with_imports(host, &doc, project_dir, &imports, opts.locked)?;
    let assets = match project_dir {
        Some(dir) => build_asset_provider_with_imports(host.fs, &doc, dir, &imports, opts.locked)?,
        None => BytesAssetProvider::new(),
    };
    diagnostics.extend(import_diagnostics.iter().cloned());
    diagnostics.extend(disk_diagnostics_with_imports(
        host.fs,
        &doc,
        project_dir,
        &imports,
    ));
    let img_sizes = image_sizes(&doc, Some(&imports), &assets);
    watch
        .charge_image_sizes(budget, &img_sizes)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let prep = DocumentPrep::new_with_budget(
        &doc,
        opts.data,
        Some(&scene_imports),
        opts.token_overrides,
        opts.data_mode,
        opts.link_policy,
        budget,
    )
    .with_image_sizes(img_sizes);
    watch
        .check_budget(budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let compiler = PageCompiler::new(&prep, &fonts);
    watch
        .check_budget(budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let page_count = compiler.page_count();
    if page_count == 0 {
        return Err(PipelineError::new(
            "render.no_pages",
            "document has no pages to render; add a page node",
            2,
        ));
    }
    let indices: Vec<usize> = match selection {
        PageSelection::All => (0..page_count).collect(),
        PageSelection::One(page) => vec![resolve_page_index(compiler.document(), page)?],
    };
    watch
        .check_pages(indices.len())
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    diagnostics.extend(govern_compile_diagnostics(
        compiler.document_diagnostics(),
        &policy,
    ));
    let compiled = map_slice(host.runner, &indices, |&page_index| {
        if !budget.proceed() {
            return None;
        }
        let item = if boxes {
            let (result, recorded) = compiler.compile_page_with_boxes(page_index, true);
            (
                with_overlay(compiler.document(), result, page_index, opts),
                Some(recorded),
            )
        } else {
            (
                compile_local_for_render(compiler.document(), &compiler, page_index, opts),
                None,
            )
        };
        if !budget.charge(item.0.scene.estimated_bytes()) {
            return None;
        }
        Some(item)
    });
    watch
        .check_budget(budget)
        .map_err(|e| e.with_import_files(import_files.clone()))?;
    let mut pages = Vec::with_capacity(compiled.len());
    for (maybe_item, page_index) in compiled.into_iter().zip(&indices) {
        let Some((result, recorded)) = maybe_item else {
            return Err(watch
                .limit_error(budget.tripped().unwrap_or(zenith_core::BudgetTrip::Time))
                .with_import_files(import_files));
        };
        let ast = compiler
            .document()
            .body
            .pages
            .get(*page_index)
            .cloned()
            .ok_or_else(|| {
                PipelineError::new(
                    "render.page_out_of_range",
                    format!("page {} is not in the document", page_index + 1),
                    2,
                )
            })?;
        diagnostics.extend(govern_compile_diagnostics(result.diagnostics, &policy));
        pages.push(CompiledPage {
            page: page_index + 1,
            ast,
            scene: result.scene,
            boxes: recorded,
        });
    }
    crate::prepare::elevate_delivery_diagnostics(&mut diagnostics, opts.data_mode);
    crate::prepare::elevate_page_field_overflow(
        compiler.document(),
        &mut diagnostics,
        opts.data_mode,
    );
    Ok(CompiledPages {
        pages,
        page_count,
        diagnostics: Diagnostic::dedup(diagnostics),
        import_files,
        fonts,
        assets,
    })
}
