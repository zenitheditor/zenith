# Recipes by document kind

Each recipe: scaffold → structure → primitives. Syntax comes from `zenith schema node <kind>`.

## Shared rules

- Scaffold with `zenith new <doc> --theme <name>` plus the canvas flags below.
- Use only ids from `zenith tokens <doc>`, plus any you add.
- Build structure from layout frames (`references/layout.md`). The outer frame takes `x`/`y` or `anchor`.
- Leave font, fill, and radius to theme defaults. Set `style="ui.*"` for a role (`references/themes.md`).
- Run the loop: `validate --json` → `fix --apply` → `render --contact-sheet <png> --scale 0.5`.
- Add a pack item only when you apply it. Leftover filter or mask tokens raise advisories.
- Library items land on a page. `reparent` an item into a layout frame.

## 1. Social square

- Scaffold: default 1080×1080.
- Structure: one column frame with accent bar, headline, one subline, CTA.
- Primitives: `text id="hero.title" style="ui.h1"`, `text id="hero.sub"`, `shape id="cta.button" style="ui.button"`. Optional Lucide icon for a concrete object.
- Margins: 64-96 px. One focal point. One accent color.
- Bespoke-token starting point: `templates/social-square.zen`.

## 2. Story / reel (9:16)

- Scaffold: `--width 1080 --height 1920`.
- Structure: as the square, inside a `safe-zone`. Keep ~120 px top and ~200 px bottom clear for app chrome.
- Anchor the content frame with `anchor-zone`. Edge bars outside the zone are chrome (advisory only).
- Text over grain or photo: set `contrast-bg` (`references/diagnostics.md`).

## 3. Banner / header

- Scaffold: `--width 1600 --height 400`.
- Structure: one row frame, `justify="space-between"`, `align="center"`: mark, message, CTA.
- Anchor the row so it survives size variants.

## 4. Poster / flyer / folded leaflet (print)

- Scaffold: `--format a4` (or `a3`, `tabloid`, `--landscape`). For folded leaflets/booklets, author panels in reading order at the finished panel size (e.g. 4 × `--format a5` pages for an A4 bi-fold, or 6 panel pages for a tri-fold).
- Structure: one column frame: title, supporting line, body or bullets, venue/date/CTA.
- A larger title needs a new size token, never a raw px font size.
- One depth motif: `pattern`, gradient token, or `light`.
- Digital sharing PDF: `zenith render <doc> --pdf <share.pdf> --colorspace srgb`.
- Commercial print PDF: `zenith render <doc> --pdf <print.pdf> --print` (add `--impose booklet|trifold|zfold|spread` for folded/2-up press sheets).

## 5. Deck / slides

- Scaffold: `--format letter --landscape --pages N`. Pages are `page.1` … `page.N`.
- Shared chrome (running head, page number, brand bar) goes on a master.
- Master ops in one tx file: `create_master`, `add_node` with the master as `parent`, `set_page_master` per page.
- Master children project under each page as `page.N/<id>`.
- One idea per page: a heading plus one visual that carries it.
- Plan the visual for every page before the first render. Pick one per page:
  - Things: Lucide icons, one per distinct thing (`references/icons.md`).
  - Steps or relations: `shape` + `connector` diagram.
  - Numbers: `chart` or `table`.
  - Place or layout: a map or plan drawn from `shape`, `ellipse`, `polygon`, and `path`.
  - Photo or screenshot: `zenith asset import` + `image`.
- A page of text in plain boxes fails. Bullets support a visual and never replace it.
- `--starter deck` is text only. Use it for page structure and master chrome, then add the planned visuals.
- Write the copy by `references/copy.md`. Detail the audience did not ask for goes in speaker notes.
- A title slide on 64 px `size.h1` can need a larger `size.display` token.
- Page numbers and footers: `color.base.content` plus `opacity`.
- Check every page in one image with `--contact-sheet`.

## 6. Flowchart / process

- Scaffold: any size, e.g. `--width 960 --height 720`.
- Nodes: `shape` kinds `terminator`, `process`, `decision`, `ellipse`. Labels pick up the `shape` default.
- Or add `@zenith/flowchart#process` / `#decision` / `#terminator` with `zenith library add`.
- Edges: always a `connector` (`route="orthogonal"`, `marker-end="arrow"`). The pack draws no edges.
- Branch labels: `span` children on the connector. Nudge with `label-offset-x` / `label-offset-y`.
- A straight chain of steps can sit in a row or column frame. Connectors still draw the arrows.
- Never use bare `line` for arrows. Never add icons for abstract steps.
- Run `zenith inspect <doc>` for instance ids before wiring connectors.

## 7. Architecture / product map

- Scaffold: any size, e.g. `--width 1280 --height 800`.
- Real things are Lucide icons. Find names with `zenith library search <term>`.
- Service groups are `frame`s with a label. Relationships are `connector`s.
- Multi-edge cards: a `ports` block (`zenith schema ports`), nine-point anchors, or divided `i/N` anchors.
- Dark themes: recolor icons before the first render (`references/icons.md`).
- Optional depth: `mesh` + one `light`.

## 8. Charts / KPIs

- Scaffold: any size.
- Data is a `chart` (`bar`, `line`, `area`, `sparkline`, `pie`, `donut`). Never hand-drawn bars.
- Grouped or stacked: `bar-mode`. Horizontal: `orientation`. Data binding: `data-ref` + `render --data`.
- Two series: if `secondary` ≈ `primary` in `zenith tokens`, use `color.primary` + `color.accent`.
- Chart text: the chart style sets `font-family`, `font-size` (`>= (px)11` on A4 so `0.875×` value labels stay above the `9px` legibility floor), and `fill`. `stroke` colours the axes (use a mid-tone border token for legible gridlines).
- Visual polish: `radius=(px)4` rounds grouped bar ends; `markers="ring"` (or `"circle"`) adds crisp data points to line/area charts.
- Title draws at 1.25 × `font-size`. Value labels draw at 0.875 × `font-size`.
- No style: text scales with the chart box and contrasts with the fill under it.
- A theme row `chart style="ui.chart"` styles every chart. Text on a dark frame takes its `.content` colour.
- KPI tile: column frame of big number, `sparkline` chart, caption.

## 9. Table / schedule

- Scaffold: `--format a4`.
- Rows of data are a `table`, never free `text` cells.
- Editorial polish: `border-style="horizontal"`, `zebra-fill=(token)"color.surface"`, and `radius=(px)6` produce clean modern tables without heavy full grids.
- Keep cell type at `size.body` or `size.caption` so rows fit.
- Pagination and data rows: set `paginate=#true` (with optional `repeat-header=#false`) to spill overflow rows onto cloned continuation pages, and use `row repeat="<key>"` with `zenith render --data <FILE>`.

## 10. Long-form article / report

- Scaffold: `--format a4 --pages N`.
- Short copy: `text` with `span`s.
- Editorial prose & paragraphs: never stuff 12+ lines into one dense span. Split multi-paragraph copy using `format="markdown"` (blank lines between paragraphs, styled with `block role="…"`) or stacked `text` nodes inside a `layout="column"` `frame` with `gap`.
- Typographic rhythm & leading: declare distinct `line-height` dimension tokens on styles (e.g. airy `(px)20`–`(px)22` on `12px`–`13px` body styles, tight `1.15×` on display/H1 styles, and `(px)24`–`(px)26` on `toc` styles). For formal multi-column prose, `align="justify" hyphenate=#true` gives clean editorial columns.
- External copy: `src="copy/body.md"` (project-relative).
- Overflow: add boxes with the same `chain` id. Only the first box holds content.
- Book parts: `footnote`, `toc`, `code` nodes, and `field` (`format="Page {page} of {pages}" align="end"` for clean single-node footers).
- Style `toc` with a dimension token `line-height` (e.g. `token id="lh.toc" type="dimension" value=(px)26`) inside a framed card so entries breathe.
- Never shrink a long text into one undersized box.

## 11. Photo + type

- Scaffold: any size, e.g. `--width 1080 --height 1350`.
- Import: `zenith asset import <file> --into <doc> --id <asset-id> --src <rel-path> --kind image`.
- Place an `image`. Clip it with an absolute `frame`.
- Grade or vignette: `@zenith/filters` and `@zenith/masks` tokens on the image (`filter=`, `mask=`).
- Put type on a solid or scrim band, or set `contrast-bg`.

## 12. Premium background

Build structure first. Then add one depth system:

| Tool | Use |
| --- | --- |
| `pattern` | dots, confetti, motif tiles (`references/pattern.md`) |
| `mesh` | technical grid, perspective plane |
| `light` | glow, ambient wash |
| gradient token | hero wash (`zenith schema token gradient`) |
| `noise` filter token | grain (`zenith schema token filter`) |

- Set `role="background"` on the depth layer. It then leaves overlap lint.
- Keep text on solid or low-noise bands.

## 13. Multi-size campaign

1. Build one master page. Anchor logo, CTA, and legal.
2. Declare a `variants` block (`zenith schema variant`).
3. Run `zenith variant <doc> --out-dir <dir> --manifest run.json`.

Details: `references/variants.md`.

## 14. Mail-merge

1. Set `role="data.<column>"` on variable `text` and `image` nodes.
2. Validate the template once.
3. Run `zenith merge <template> <data.csv> --out-dir <dir> --name-by <col> --manifest run.json`.
4. Check the longest row for overflow.

## 15. Brand from hex

- Run `zenith theme new <name> --scheme light --primary '<hex>'` (see `zenith theme new --help`).
- Then run `zenith theme apply <pack> <doc> --apply`.
- For a full kit: `references/brand.md`, `templates/brand.md`, `templates/brand-kit.zen`.

## Anti-patterns

| Instead of | Use |
| --- | --- |
| Hand-computed x/y for stacked siblings | layout `frame` |
| `rect` + centered `text` button | `shape id="cta.button" style="ui.button"` |
| Font/fill/radius on every node of a themed doc | theme defaults and `ui.*` styles |
| Fixed `h` on text inside a layout frame | omitted `h` |
| Deck pages of text in plain boxes | one icon, diagram, chart, drawing, or image per page |
| Coined labels, jargon, detail nobody asked for | plain words and speaker notes (`references/copy.md`) |
| Hand-drawn bar chart | `chart` |
| `line` arrows | `connector` |
| Generic boxes for servers, databases, clouds | Lucide icons |
| Guessed icon names | `zenith library search` |
| `color.base.300` as text on dark themes | `color.base.content` + `opacity` |
| Hand-tokenizing raw literals | `zenith fix --apply` |
| Shrinking type to clear overflow | bigger box, reflow, or `chain` |
| Hand-imposing `[4\|1]` / `[2\|3]` panels on one spread | author pages `1..N` in reading order + `--impose booklet` |
| Five background effects | one motif |
