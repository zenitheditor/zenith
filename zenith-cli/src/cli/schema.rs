//! Argument types for `zenith schema` and its subcommands.

use clap::{Args, Subcommand};

/// Arguments for `zenith schema`.
#[derive(Debug, Args)]
#[command(after_help = "EXAMPLES:\n  \
zenith schema                       # overview: counts + drill-in hints\n  \
zenith schema nodes                 # list all node kinds with summaries\n  \
zenith schema node pattern          # attributes for one node kind\n  \
zenith schema ops                   # list all transaction ops\n  \
zenith schema op set_fill           # summary for one op\n  \
zenith schema tokens                # list all token types with summaries\n  \
zenith schema token gradient        # value form + children + example for one token type\n  \
zenith schema page                  # attributes for a page declaration\n  \
zenith schema asset                 # attributes for an asset declaration\n  \
zenith schema document              # attributes for the document root\n  \
zenith schema ports                 # ports block and port entry structure\n  \
zenith schema variant               # variants block and override entry structure\n  \
zenith schema diagnostics           # diagnostic-policy verbs + governable codes\n  \
zenith schema brand                 # brand-contract block (allowed colors/fonts/weights)\n  \
zenith schema block                 # block role declaration: vocab, props, scopes, cascade\n  \
zenith schema style                 # styles block keys + create_style / set_style_property\n  \
zenith schema nodes --json          # machine-readable JSON")]
pub struct SchemaArgs {
    #[command(subcommand)]
    pub command: Option<SchemaSub>,

    /// Emit machine-readable JSON instead of human-readable text.
    #[arg(long, global = true)]
    pub json: bool,
}

/// Subcommands of `zenith schema`.
#[derive(Debug, Subcommand)]
pub enum SchemaSub {
    /// Everything needed to write a document, in one read.
    ///
    /// A complete working document, the layout rules, and the common attributes of
    /// page, frame, text, rect, ellipse, line, and image. Read this before writing
    /// or changing a file by hand.
    Write,

    /// List all authorable node kinds with their one-line summaries.
    Nodes,

    /// Show the summary and recognized attributes for one node kind.
    Node {
        /// The node kind to look up (e.g. `rect`, `text`, `pattern`).
        kind: String,

        /// Print the full prose and every attribute row. By default long prose is cut at a sentence and attribute families such as `padding-x` fold into their base row.
        #[arg(long)]
        notes: bool,
    },

    /// List all transaction ops with their one-line summaries.
    Ops,

    /// Show the summary, JSON fields, and a working example for one transaction op.
    Op {
        /// The op name to look up (e.g. `set_fill`, `add_node`).
        name: String,
    },

    /// Show the recognized attributes for a `page` declaration.
    ///
    /// Lists every attribute the parser recognises on a `page` node:
    /// geometry (w, h), margins, bleed, baseline-grid, line-jumps, parity,
    /// and master.
    Page,

    /// Show the recognized attributes for an `asset` declaration.
    ///
    /// Lists every attribute the parser recognises on an `asset` node inside
    /// the `assets { … }` block: id, kind, src, sha256, producer provenance
    /// (producer-kind, producer-source), and the full suite of AI-provenance
    /// fields (ai-prompt, ai-model, ai-provider, …).
    Asset,

    /// Show the recognized attributes for the document root (`zenith` node).
    ///
    /// Lists every attribute the parser recognises on the top-level `zenith`
    /// node and the `document { … }` child block: version, colorspace, doc-id,
    /// mirror-margins, page-progression, spread-gutter, margin-*, and more.
    Document,

    /// List all authorable token types with their one-line summaries.
    ///
    /// Shows every recognized `type=` value for a token node (color, dimension,
    /// fontFamily, fontWeight, gradient, shadow, filter, mask, number) with a
    /// one-line description. Use `zenith schema token <type>` for the full
    /// value form, child-node structure, and a working example.
    Tokens,

    /// Show the value form, child-node structure, and a working example for one token type.
    ///
    /// Describes exactly what to write for a given `type=` value: whether the
    /// token takes an inline `value=` literal (color, dimension, number,
    /// fontFamily, fontWeight) or is defined by child nodes (gradient, shadow,
    /// filter, mask), including the exact syntax for each.
    Token {
        /// The token type to look up (e.g. `color`, `gradient`, `shadow`).
        #[arg(value_name = "TYPE")]
        ty: String,
    },

    /// Show the structure of the `ports` block and the `port` entry.
    ///
    /// Documents the `ports { port node="…" id="…" anchor="…" }` block that
    /// declares named connector attachment points on a node. Covers the three
    /// required attributes (`node`, `id`, `anchor`), where the block may appear
    /// (page and component scope), how a connector references a port as
    /// `node#port`, and the diagnostics emitted for duplicate/invalid/unknown
    /// ports. Includes a concrete worked example.
    Ports,

    /// Show the motion grammar: transitions, build-step cues, morphs, camera, and notes.
    ///
    /// Covers the step model and pacing, page motion attributes and children,
    /// the node `motion { cue … }` block, every preset, trigger, transition
    /// kind, and named easing, and which export (`--html`, `--frames`,
    /// `--pipe-ffmpeg`, `--pdf --expand-steps`) renders each feature.
    Motion,

    /// Show the structure of the `variants` block and the `override` entry.
    ///
    /// Documents the `variants { variant id=… source=<page-id> w=(px)N h=(px)N { … } }`
    /// block structure, the `override node="<id>" …` entry, and its recognised
    /// properties: `node` (required, the target node id selector — NOT `id`),
    /// `visible` (#true/#false), `text` (string), `fill` (token ref),
    /// geometry `x`/`y`/`w`/`h` (typed dimensions, e.g. `(px)100`, and
    /// `hug`/`fill` for `w`/`h`), `font-size` (token ref), and the frame
    /// layout keys `layout`, `gap`, `wrap-gap`, `padding*`, `justify`,
    /// `align`, `wrap`. Includes a concrete worked example.
    Variant,

    /// Show the in-file diagnostic-policy verbs and the governable diagnostic codes.
    ///
    /// Lists the three policy verbs (`allow`, `deny`, `warn`) usable inside a
    /// root `diagnostics { … }` block, what each does, the precedence note
    /// (in-file policy now; CLI flags/config resolve in a later unit), and the
    /// full list of governable diagnostic codes (code · severity · summary).
    /// Integrity Errors are listed as non-suppressible.
    ///
    /// With FILTER, lists only the codes whose name or summary contains the
    /// text (case-insensitive), Errors included. Use it to look up one area,
    /// for example `zenith schema diagnostics font`.
    Diagnostics {
        /// Keep only codes whose name or summary contains this text.
        #[arg(value_name = "FILTER")]
        filter: Option<String>,
    },

    /// Show the structure and semantics of the top-level `brand { … }` block.
    ///
    /// Documents the three optional child nodes (`colors`, `fonts`, `weights`),
    /// placement (top-level sibling of `tokens`/`assets`/`document` inside
    /// `zenith version=1 { … }`), the absent-child = unconstrained rule, and
    /// the three diagnostic codes emitted when resolved token values fall outside
    /// the declared contract (`brand.color_off_palette`, `brand.font_not_allowed`,
    /// `brand.weight_not_allowed`). Shows how to elevate these Warnings to
    /// blocking Errors for a CI gate via `--deny` or an in-file `diagnostics`
    /// policy. Includes a complete worked example.
    Brand,

    /// Show the `block role="…"` declaration: role vocabulary, properties, scopes, and cascade.
    ///
    /// Documents the `block` leaf declaration that maps a markdown block role
    /// (h1–h6, p, blockquote, li, code-block, hr) to style and spacing overrides.
    /// Declarable at three scopes: document body, page, and text node. The cascade
    /// precedence is text > page > document (highest specificity wins). Block decls
    /// are consumed only on text nodes with `format="markdown"`.
    Block,

    /// Show the `styles { style id=… { … } }` block: recognized keys and tx ops.
    ///
    /// Documents placement, the recognized visual property keys (`fill`,
    /// `font-family`, …), and the transaction ops `create_style`,
    /// `set_style_property`, and `delete_style`. Includes a worked example.
    Style,

    /// Show the `defaults { <kind> style=… }` block: placement, rows, and cascade.
    ///
    /// Documents the document-level (after `styles`) and page-level (page body
    /// start) placements, the `<kind> style="…" [text-style="…"]` row, the
    /// accepted kinds, the cascade, and the diagnostics. Includes a worked
    /// example.
    Defaults,
}
