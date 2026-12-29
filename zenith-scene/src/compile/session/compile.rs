//! [`PageCompiler::compile_page`]: compile one page into a display list.

use zenith_core::{Diagnostic, FontProvider, Node, Page, dim_to_px};
use zenith_layout::{RustybuzzEngine, SHAPE_CACHE_OVERLAY_CAP_BYTES, effective_shape_cache_cap};

use crate::ir::{Paint, Rect, Scene, SceneCommand};

use std::collections::BTreeMap;

use super::super::anchor::build_anchor_map;
use super::super::backdrop::page_backdrop;
use super::super::boxes::{BoxRecorder, CompiledBox, Recorded};
use super::super::container;
use super::super::crop;
use super::super::ctx::{MotionFrame, NodeCtx};
use super::super::dispatch::compile_node;
use super::super::field::{
    FieldCtx, build_connector_targets, build_node_boxes, build_port_map, compute_live_area,
};
use super::super::footnote;
use super::super::intrinsic::lower_expanded;
use super::super::line_jumps;
use super::super::lint::{LintEnv, PaintEnv, lint_page, note_flow_on_overflow};
use super::super::page_source::{PageSourceEnv, compile_page_source};
use super::super::paint::{resolve_property_color, resolve_property_gradient};
use super::super::text::ShapeEnv;
use super::super::{CompileOptions, CompileResult, RenderCtx};
use super::fonts::FontsRef;
use super::page::PageCompiler;
use zenith_motion::{BoxBounds, MotionPlan};

impl<F: ?Sized + FontProvider> PageCompiler<'_, F> {
    /// Compile the page at `page_index` (0-based) into a [`CompileResult`].
    ///
    /// Diagnostics: the shared document diagnostics first, then this page's.
    /// Page 0 also reports the text-chain and table-flow diagnostics. Repeats
    /// are removed, first occurrence kept. An empty document or an
    /// out-of-range index returns an empty scene with a `scene.no_pages` or
    /// `scene.page_out_of_range` advisory.
    #[must_use]
    pub fn compile_page(&self, page_index: usize) -> CompileResult {
        self.compile_page_with(page_index, true, true, CompileOptions::default())
            .0
    }

    /// Compile the page at `page_index` with explicit [`CompileOptions`].
    #[must_use]
    pub fn compile_page_with_options(
        &self,
        page_index: usize,
        options: CompileOptions,
    ) -> CompileResult {
        self.compile_page_with(page_index, true, true, options).0
    }

    /// Compile the page at `page_index` with only its own diagnostics.
    ///
    /// The document diagnostics are left out: the shared data, import, and
    /// token diagnostics, and the page-0 chain and table-flow diagnostics.
    /// Read them once through [`PageCompiler::document_diagnostics`]. The
    /// scene is identical to [`PageCompiler::compile_page`].
    #[must_use]
    pub fn compile_page_local(&self, page_index: usize) -> CompileResult {
        self.compile_page_with(page_index, false, true, CompileOptions::default())
            .0
    }

    /// Compile the page at `page_index` with only its own diagnostics and
    /// explicit [`CompileOptions`].
    #[must_use]
    pub fn compile_page_local_with_options(
        &self,
        page_index: usize,
        options: CompileOptions,
    ) -> CompileResult {
        self.compile_page_with(page_index, false, true, options).0
    }

    /// Compile the page at `page_index` and record the final geometry of
    /// every node it compiles, in one pass.
    ///
    /// With `lint`, the result equals [`PageCompiler::compile_page`]. Without
    /// it, the page lint diagnostics (ink overlap, occlusion, contrast,
    /// arrangement, and the rest) are left out and the lint cost is saved.
    /// The scene is the same either way.
    ///
    /// The boxes are by id, in page-absolute px (see [`CompiledBox`]):
    /// anchors resolved, text heights measured, footnotes in their zone,
    /// line / path / connector boxes from their stroked bounds. Master
    /// projections record as `<page-id>/<id>`, instance content as
    /// `<instance-id>/<id>`, and pattern motif instances as
    /// `<pattern-id>/<index>/<motif-id>`. Guide nodes and nodes that fail to
    /// compile have no box. Empty for an out-of-range index.
    #[must_use]
    pub fn compile_page_with_boxes(
        &self,
        page_index: usize,
        lint: bool,
    ) -> (CompileResult, BTreeMap<String, CompiledBox>) {
        let (result, recorded) =
            self.compile_page_with(page_index, true, lint, CompileOptions::default());
        (result, recorded.map(|r| r.boxes).unwrap_or_default())
    }

    /// The static box of every node on `page_index` in page px, computed once
    /// per page. Motion scale and rotation pivot on its center; camera `focus`
    /// frames it. Empty for an out-of-range index.
    fn motion_boxes(&self, page_index: usize) -> &BTreeMap<String, BoxBounds> {
        static EMPTY: BTreeMap<String, BoxBounds> = BTreeMap::new();
        let Some(cell) = self.motion_boxes.get(page_index) else {
            return &EMPTY;
        };
        cell.get_or_init(|| {
            self.compiled_boxes(page_index)
                .into_iter()
                .map(|(id, b)| {
                    let r = b.rect;
                    (
                        id,
                        BoxBounds {
                            x: r.x,
                            y: r.y,
                            w: r.w,
                            h: r.h,
                        },
                    )
                })
                .collect()
        })
    }

    /// The compiled motion plan of `page_index`, computed once per page.
    /// `None` for an out-of-range index.
    fn motion_plan(&self, page_index: usize) -> Option<&MotionPlan> {
        let page = self.lowered.body.pages.get(page_index)?;
        let cell = self.motion_plans.get(page_index)?;
        Some(cell.get_or_init(|| zenith_motion::compile_page_motion(page, &self.prep.resolved)))
    }

    /// The page's `camera` keyframes resolved to poses, with the same page
    /// size and node boxes the render uses. Empty for a page with no camera
    /// or no valid size.
    #[must_use]
    pub fn camera_targets(&self, page_index: usize) -> Vec<zenith_motion::CameraTarget> {
        let Some(page) = self.lowered.body.pages.get(page_index) else {
            return Vec::new();
        };
        if page.motion.camera.is_empty() {
            return Vec::new();
        }
        let (Some(page_w), Some(page_h)) = (
            dim_to_px(page.width.value, &page.width.unit),
            dim_to_px(page.height.value, &page.height.unit),
        ) else {
            return Vec::new();
        };
        let Some(plan) = self.motion_plan(page_index) else {
            return Vec::new();
        };
        zenith_motion::resolve_camera_targets(
            plan,
            page_w,
            page_h,
            Some(self.motion_boxes(page_index)),
        )
    }

    /// The boxes of [`PageCompiler::compile_page_with_boxes`] without lint,
    /// the scene dropped.
    #[must_use]
    pub fn compiled_boxes(&self, page_index: usize) -> BTreeMap<String, CompiledBox> {
        self.compile_page_with_boxes(page_index, false).1
    }

    /// Document diagnostics, reported once per document.
    ///
    /// The shared data, import, and token diagnostics first, then the
    /// text-chain and table-flow diagnostics. Repeats are removed.
    #[must_use]
    pub fn document_diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = self.prep.shared_diagnostics.clone();
        diagnostics.extend(self.page0_diagnostics.iter().cloned());
        self.prep.id_aliases.scrub(&mut diagnostics);
        Diagnostic::dedup(diagnostics)
    }

    /// Compile one page and record its boxes. The lint, when on, reads the
    /// boxes of this same compile. `None` boxes only for a page that fails
    /// before any node compiles.
    fn compile_page_with(
        &self,
        page_index: usize,
        with_document: bool,
        lint: bool,
        options: CompileOptions,
    ) -> (CompileResult, Option<Recorded>) {
        let recorder = BoxRecorder::default();
        let boxes = Some(&recorder);
        let prep = self.prep;
        let doc: &zenith_core::Document = &self.lowered;
        let mut diagnostics: Vec<Diagnostic> = if with_document {
            prep.shared_diagnostics.clone()
        } else {
            Vec::new()
        };

        let Some(page) = doc.body.pages.get(page_index) else {
            diagnostics.push(missing_page_diagnostic(doc, page_index));
            return (empty_result(diagnostics), None);
        };
        let Some(page_w) = page_dimension_px(page, "width", &mut diagnostics) else {
            return (empty_result(diagnostics), None);
        };
        let Some(page_h) = page_dimension_px(page, "height", &mut diagnostics) else {
            return (empty_result(diagnostics), None);
        };

        let bleed = page_bleed(page);
        let media_w = page_w + 2.0 * bleed;
        let media_h = page_h + 2.0 * bleed;

        let mut scene = Scene::new(media_w, media_h);
        // Outermost media-edge clip.
        scene.commands.push(SceneCommand::PushClip {
            x: 0.0,
            y: 0.0,
            w: media_w,
            h: media_h,
        });
        // Camera: pan and zoom every page command, background included, as
        // the HTML presenter's camera group does. Identity pushes nothing.
        let camera = options
            .motion_query
            .filter(|_| !page.motion.camera.is_empty())
            .map(|query| zenith_motion::evaluate_camera(&self.camera_targets(page_index), query))
            .filter(|pose| !pose.is_identity());
        if let Some(pose) = camera {
            let [a, b, c, d, e, f] = pose.matrix(page_w, page_h, (bleed, bleed));
            scene
                .commands
                .push(SceneCommand::PushTransformMatrix { a, b, c, d, e, f });
        }
        self.emit_background(page, media_w, media_h, &mut scene, &mut diagnostics);

        let resolved = &prep.resolved;
        let anchors = build_anchor_map(page, page_w, page_h, resolved);

        // Document-wide chain and flow diagnostics surface on page 0 only.
        if with_document && page_index == 0 {
            diagnostics.extend(self.page0_diagnostics.iter().cloned());
        }
        // This page's auto-layout and lowered-geometry diagnostics.
        if let Some(layout) = self.page_layout_diagnostics.get(page_index) {
            diagnostics.extend(layout.iter().cloned());
        }

        // One engine per page compile. Each face parses at most once here.
        let fonts_ref = FontsRef(self.fonts);
        let fonts: &dyn FontProvider = &fonts_ref;
        let overlay_cap =
            effective_shape_cache_cap(SHAPE_CACHE_OVERLAY_CAP_BYTES, prep.budget.max_bytes());
        let engine = RustybuzzEngine::with_base_shape_cache(
            &self.font_faces,
            &self.shape_cache,
            overlay_cap,
        );
        #[cfg(test)]
        let overlay_engine = &engine;

        // Per-page field context. Parity and live area mirror the validator.
        let page_index_1based = page_index + 1;
        let is_recto = doc.page_is_recto(page, page_index_1based);
        let mirror_margins = doc.mirror_margins.unwrap_or(false);
        let rtl_book = crate::compile::util::doc_is_rtl(doc);
        let live_area = compute_live_area(
            doc,
            page,
            page_w,
            page_h,
            is_recto,
            mirror_margins,
            rtl_book,
        );
        let footnote_markers = footnote::collect_footnote_markers(page);
        let import_scopes = &self.import_scopes;
        let node_boxes =
            build_node_boxes(&page.children, resolved, &self.component_map, import_scopes);
        let connector_targets = build_connector_targets(
            page,
            &node_boxes,
            resolved,
            &self.component_map,
            import_scopes,
        );
        let port_map = build_port_map(page, &self.component_map, import_scopes);
        let section_assign = self
            .section_assignments
            .get(page_index)
            .and_then(|opt| *opt);

        let field_ctx = FieldCtx {
            page_index_1based,
            is_recto,
            live_area,
            page_index_by_node_id: &self.page_index_by_node_id,
            footnote_markers: &footnote_markers,
            node_boxes: &node_boxes,
            connector_target_kinds: &connector_targets.kinds,
            connector_outline_boxes: &connector_targets.outline_boxes,
            connector_closed_rings: &connector_targets.closed_rings,
            connector_open_polylines: &connector_targets.open_polylines,
            connector_path_geometries: &connector_targets.path_geometries,
            port_map: &port_map,
            total_pages: doc.body.pages.len(),
            pages: &doc.body.pages,
            section_page_index: section_assign.map(|a| a.page_index_in_section),
            section_page_count: section_assign.map(|a| a.page_count),
            section_folio_start: section_assign.map(|a| a.folio_start),
            section_folio_style: section_assign.and_then(|a| a.folio_style),
            section_name: section_assign.map(|a| a.name),
            native_digits: super::super::util::doc_uses_native_digits(doc),
            table_sums: Some(&self.table_sums),
            table_group_sums: Some(&self.table_group_sums),
            group_index: None,
        };

        let motion_states = options.motion_query.and_then(|query| {
            if page.motion.nodes.is_empty() {
                None
            } else {
                let plan = self.motion_plan(page_index)?;
                let boxes = self.motion_boxes(page_index);
                let extras = zenith_motion::evaluate_extras(plan, query);
                Some(MotionFrame {
                    states: zenith_motion::evaluate_plan(plan, query),
                    boxes,
                    lines: extras.lines,
                    follow: super::motion_frame::follow_offsets(page, &extras.follow, boxes),
                    series: extras.series,
                })
            }
        });

        let node_cx = NodeCtx {
            resolved,
            style_map: &self.style_map,
            components: &self.component_map,
            imports: import_scopes,
            fonts,
            engine: &engine,
            chains: &self.chains,
            flows: &self.flows,
            anchors: &anchors,
            field_ctx: &field_ctx,
            md_blocks: &prep.md_blocks,
            page_block_styles: &page.block_styles,
            doc_block_styles: &doc.body.block_styles,
            image_sizes: &prep.image_sizes,
            boxes,
            backdrop: page_backdrop(page.background.as_ref(), resolved),
            emit_node_groups: options.emit_node_groups,
            page_motion: (!page.motion.is_empty()).then_some(&page.motion),
            motion_states: motion_states.as_ref(),
            budget: prep.budget,
        };

        let doc_dir = if crate::compile::util::doc_is_rtl(doc) {
            zenith_core::TextDirection::Rtl
        } else {
            zenith_core::TextDirection::Ltr
        };
        let root_ctx = root_render_ctx(page, bleed).with_direction(doc_dir);

        // Indices of each top-level connector's `StrokePolyline`, for the
        // opt-in line-jump post-pass.
        let mut connector_strokes: Vec<usize> = Vec::new();

        // Master projection, under the page's own children. Projected ids get
        // the page id prefix. An unknown master is skipped.
        let mut master_nodes: Vec<Node> = Vec::new();
        if let Some(master_id) = &page.master
            && let Some(master) = self.master_map.get(master_id.as_str())
        {
            let mut projected = master.children.clone();
            let prefix = format!("{}/", page.id);
            container::prefix_ids_in_children(&mut projected, &prefix);
            // Masters lower per page: a field measures against this page.
            lower_expanded(&mut projected, node_cx, root_ctx, &mut diagnostics);
            for node in &projected {
                compile_node(
                    node,
                    node_cx,
                    &mut scene.commands,
                    &mut diagnostics,
                    &mut connector_strokes,
                    root_ctx,
                );
            }
            master_nodes = projected;
        }

        compile_page_source(
            PageSourceEnv {
                page,
                page_w,
                page_h,
                root_ctx,
                fonts,
                data: prep.data,
                graph: prep.imports,
                scopes: import_scopes,
            },
            &mut scene.commands,
            &mut diagnostics,
        );

        // Page children in source order (first = bottom).
        for node in &page.children {
            compile_node(
                node,
                node_cx,
                &mut scene.commands,
                &mut diagnostics,
                &mut connector_strokes,
                root_ctx,
            );
        }

        // Opt-in connector line-jumps. Only "arc" and "gap" change commands.
        if let Some(mode) = page.line_jumps.as_deref()
            && (mode == "arc" || mode == "gap")
            && let Some(remap) =
                line_jumps::apply_line_jumps(&mut scene.commands, &connector_strokes, mode)
        {
            recorder.remap_commands(&remap);
        }

        // Footnote zone, on top of body content and inside the media clip.
        footnote::compile_footnote_zone(
            page,
            live_area,
            footnote::FootnoteZoneEnv {
                markers: &footnote_markers,
                resolved,
                style_map: &self.style_map,
                fonts,
                engine: &engine,
                chains: &self.chains,
                anchors: &anchors,
                field_ctx: &field_ctx,
                boxes,
            },
            &mut scene.commands,
            &mut diagnostics,
            root_ctx,
        );

        if camera.is_some() {
            scene.commands.push(SceneCommand::PopTransform);
        }
        scene.commands.push(SceneCommand::PopClip);

        // Crop marks sit outside the clip, in the bleed margin. The trim box is
        // the inner page rectangle. With no bleed, `trim` stays `None`.
        if bleed > 0.0 {
            crop::emit_crop_marks(&mut scene.commands, bleed, page_w, page_h);
            scene.trim = Some(Rect {
                x: bleed,
                y: bleed,
                w: page_w,
                h: page_h,
            });
        }

        // Visual QA over the final geometry: ink overlap, occlusion, label
        // overflow, and text / label contrast.
        let recorded = recorder.into_parts();
        if lint {
            let env = LintEnv {
                page,
                authored: prep.document().body.pages.get(page_index),
                master: &master_nodes,
                commands: &scene.commands,
                bleed,
                paint: PaintEnv {
                    resolved,
                    style_map: &self.style_map,
                    assets: &doc.assets.assets,
                },
                imports: import_scopes,
                shape: ShapeEnv {
                    engine: &engine,
                    fonts,
                },
                compiled: &diagnostics,
                margins_declared: {
                    let (i, o, t, b) = doc.effective_margins(page);
                    i.is_some() || o.is_some() || t.is_some() || b.is_some()
                },
                print: doc.is_print_page(page),
                image_sizes: &prep.image_sizes,
            };
            let found = lint_page(&env, &recorded);
            diagnostics.extend(found);
        }

        // Internal defaults copy ids never leave the compile.
        prep.id_aliases.scrub(&mut diagnostics);
        note_flow_on_overflow(&page.children, &mut diagnostics);

        #[cfg(test)]
        if let Some(stats) = overlay_engine.shape_cache_stats() {
            LAST_OVERLAY_STATS.with(|slot| slot.set(Some(stats)));
        }
        (
            CompileResult {
                scene,
                diagnostics: Diagnostic::dedup(diagnostics),
            },
            Some(recorded),
        )
    }

    /// Fill the whole media box with the page background, when one is set.
    fn emit_background(
        &self,
        page: &Page,
        media_w: f64,
        media_h: f64,
        scene: &mut Scene,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let Some(bg_prop) = &page.background else {
            return;
        };
        let resolved = &self.prep.resolved;
        let paint = if let Some(gradient) = resolve_property_gradient(bg_prop, resolved, &page.id) {
            Paint::Gradient(gradient)
        } else if let Some(color) = resolve_property_color(bg_prop, resolved, diagnostics, &page.id)
        {
            Paint::solid(color)
        } else {
            return;
        };
        scene.commands.push(SceneCommand::FillRect {
            x: 0.0,
            y: 0.0,
            w: media_w,
            h: media_h,
            paint,
        });
    }
}

/// Advisory for a page index with no page: no pages at all, or out of range.
fn missing_page_diagnostic(doc: &zenith_core::Document, page_index: usize) -> Diagnostic {
    if doc.body.pages.is_empty() {
        Diagnostic::advisory(
            "scene.no_pages",
            "document has no pages; an empty scene is returned",
            None,
            Some(doc.body.id.clone()),
        )
    } else {
        Diagnostic::advisory(
            "scene.page_out_of_range",
            format!(
                "page index {} is out of range; document has {} page(s)",
                page_index,
                doc.body.pages.len()
            ),
            None,
            Some(doc.body.id.clone()),
        )
    }
}

/// Page `axis` ("width" or "height") in pixels. An unsupported unit pushes a
/// `scene.unsupported_unit` advisory and returns `None`.
fn page_dimension_px(page: &Page, axis: &str, diagnostics: &mut Vec<Diagnostic>) -> Option<f64> {
    let dim = if axis == "width" {
        &page.width
    } else {
        &page.height
    };
    let px = dim_to_px(dim.value, &dim.unit);
    if px.is_none() {
        diagnostics.push(Diagnostic::advisory(
            "scene.unsupported_unit",
            format!(
                "page '{}' {axis} uses an unsupported unit; cannot compile scene",
                page.id
            ),
            page.source_span,
            Some(page.id.clone()),
        ));
    }
    px
}

/// Empty scene with `diagnostics`.
fn empty_result(diagnostics: Vec<Diagnostic>) -> CompileResult {
    CompileResult {
        scene: Scene::new(0.0, 0.0),
        diagnostics,
    }
}

/// The page's print bleed in px. An absent, unresolvable, or non-positive
/// bleed is 0, which is the no-bleed path.
pub(super) fn page_bleed(page: &Page) -> f64 {
    page.bleed
        .as_ref()
        .and_then(|d| dim_to_px(d.value, &d.unit))
        .filter(|&px| px > 0.0)
        .unwrap_or(0.0)
}

/// Root render context: shifted into the trim box under a bleed, with the
/// page baseline grid when it resolves to a positive pixel pitch.
pub(super) fn root_render_ctx(page: &Page, bleed: f64) -> RenderCtx {
    let mut root_ctx = if bleed > 0.0 {
        RenderCtx::root_offset(bleed, bleed)
    } else {
        RenderCtx::root()
    };
    root_ctx.baseline_grid = page
        .baseline_grid
        .as_ref()
        .and_then(|d| dim_to_px(d.value, &d.unit))
        .filter(|g| g.is_finite() && *g > 0.0);
    root_ctx
}

#[cfg(test)]
mod tests {
    use zenith_core::{KdlAdapter, KdlSource, default_provider};

    use super::super::super::DocumentPrep;
    use super::*;

    const THREE_PAGES: &str = r##"zenith version=1 {
  project id="proj.s" name="S"
  tokens format="zenith-token-v1" {}
  styles {}
  document id="doc.s" title="S" {
    page id="page.1" w=(px)60 h=(px)40 background=(data)"c"
    page id="page.2" w=(px)60 h=(px)40 background=(data)"c"
    page id="page.3" w=(px)60 h=(px)40 background=(data)"c"
  }
}
"##;

    #[test]
    fn local_compile_omits_document_diagnostics_and_keeps_the_scene() {
        let doc = KdlAdapter.parse(THREE_PAGES.as_bytes()).expect("parse");
        let fonts = default_provider();
        let prep = DocumentPrep::new(&doc, None, None);
        let compiler = PageCompiler::new(&prep, &fonts);
        let document = compiler.document_diagnostics();
        assert_eq!(
            document
                .iter()
                .filter(|d| d.code == "data.no_context")
                .count(),
            1
        );
        for page_index in 0..3 {
            let full = compiler.compile_page(page_index);
            let local = compiler.compile_page_local(page_index);
            assert_eq!(
                full.scene.to_json().expect("scene JSON"),
                local.scene.to_json().expect("scene JSON")
            );
            assert!(local.diagnostics.iter().all(|d| !document.contains(d)));
            let mut joined = document.clone();
            joined.extend(local.diagnostics);
            for d in &full.diagnostics {
                assert!(joined.contains(d), "missing {d:?}");
            }
        }
    }

    const MOTION_PAGE: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {
    token id="color.fg" type="color" value="#f8fafc"
  }
  styles {}
  document id="doc.m" {
    page id="page.1" w=(px)200 h=(px)100 {
      camera step=1 focus="card" zoom=2 duration=(ms)200
      rect id="card" x=(px)20 y=(px)20 w=(px)40 h=(px)20 fill=(token)"color.fg" {
        motion {
          cue step=1 preset="fade" duration=(ms)200
        }
      }
    }
  }
}
"##;

    #[test]
    fn motion_plan_is_cached_per_page() {
        let doc = KdlAdapter.parse(MOTION_PAGE.as_bytes()).expect("parse");
        let fonts = default_provider();
        let prep = DocumentPrep::new(&doc, None, None);
        let compiler = PageCompiler::new(&prep, &fonts);

        assert!(compiler.motion_plans[0].get().is_none());
        let _ = compiler.compile_page_with_options(
            0,
            CompileOptions {
                emit_node_groups: false,
                motion_query: Some(zenith_motion::MotionQuery::StepProgress {
                    step: 1,
                    t_ms: 100.0,
                }),
            },
        );
        let first = compiler.motion_plans[0]
            .get()
            .expect("motion plan populated by compile_page_with_options");
        let targets = compiler.camera_targets(0);
        assert!(!targets.is_empty());
        let second = compiler.motion_plan(0).expect("cached motion plan");
        assert!(std::ptr::eq(first, second));
        assert!(compiler.motion_plan(1).is_none());
    }
}

#[cfg(test)]
std::thread_local! {
    static LAST_OVERLAY_STATS: std::cell::Cell<Option<zenith_layout::ShapeCacheStats>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod shape_cache_tests {
    use super::super::super::DocumentPrep;
    use super::*;
    use zenith_core::{KdlAdapter, KdlSource, default_provider};

    #[test]
    fn page_compiles_add_no_misses_for_prepass_table_words() {
        let words = [
            "Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India",
            "Juliet",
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
        assert!(compiler.page_count() > 1);

        for page_index in 0..compiler.page_count().min(3) {
            LAST_OVERLAY_STATS.with(|slot| slot.set(None));
            let _ = compiler.compile_page(page_index);
            let stats = LAST_OVERLAY_STATS
                .with(|slot| slot.get())
                .expect("overlay stats recorded");
            assert_eq!(
                stats.misses, 0,
                "page {page_index} added misses for pre-pass words: {stats:?}"
            );
            assert_eq!(
                stats.shaped_calls, 0,
                "page {page_index} shaped pre-pass words again: {stats:?}"
            );
            assert!(stats.hits > 0, "expected hits on page {page_index}");
        }
    }
}
