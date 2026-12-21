# Agentic workflow — candidates, history, AXP / MCP

Takes a vague brief to a finished, auditable design. The `.zen` holds only final content.

Process state (candidates, lifecycle, history) lives in the workspace store, keyed by `doc-id`. Never hand-edit it. Flags: `zenith workspace --help`.

## 1. Plan for addressability

- Start with `zenith new <doc> --theme <name>`. Identity and the store attach on the first edit.
- Give every node a stable `id`. Each edit is then one precise `tx` op.
- Give each layer group a `semantic-role`, plus optional `layer-priority` / `intensity`.
- Write acceptance criteria (e.g. title contrast `Lc` ≥ 60). Check them with `validate` and the render.
- Keep the brief off the deliverable page. A short `role="guide"` note is fine.

## 2. Generate candidates

Edit the document to one take. Then snapshot it with `zenith workspace scratch new <doc>`.

- `--page <id>` limits the snapshot to one page (default `*`).
- `--status`, `--notes`, `--workspace-role`, `--cleanup-policy`, `--promotion-target` record intent.
- Keep all takes on the same tokens. A palette change is then one edit.

## 3. Check each take

1. `zenith validate <doc> --json`. With no Errors this also reports overflow, contrast, and lint.
2. `zenith fix <doc> --apply` for machine-fixable diagnostics.
3. `zenith render <doc> --contact-sheet <png> --scale 0.5 --json`. Open the PNG.
4. Revise nodes by id with `tx`. Re-snapshot.

Critique method: `references/design-critique.md`.

## 4. Select and promote

| Step | Command |
| --- | --- |
| List | `zenith workspace scratch list <doc>` |
| Detail | `zenith workspace scratch show <doc> <cand>` |
| Set status | `zenith workspace candidate <doc> <cand> selected` (or `rejected`) |
| Promote | `zenith workspace promote <doc> <cand> --into <page-id>` |
| Clean up | `zenith workspace finalize <doc>` |

- Only a `selected` candidate promotes.
- Promote deep-copies the candidate page into the target page. Ids get a suffix (default `.promoted`, or `--id-suffix`).
- Promote validates, writes in place, and records a version.
- `finalize` removes candidates that are `rejected` with cleanup policy `delete`.
- After promote, run `validate` and `render` on the deliverable.

## 5. History and portability

| Need | Command |
| --- | --- |
| Versions | `zenith history <doc>` |
| Checkpoint | `zenith version <doc> "<name>"` |
| Step back / forward | `zenith undo <doc>` · `zenith redo <doc>` |
| Restore | `zenith restore <doc> <rev>` |
| Capture a hand edit | `zenith sync <doc>` |
| Move the store | `zenith workspace bundle <doc> --out <file>` · `zenith workspace unbundle <file>` |

Name a checkpoint before risky steps such as promotion.

## 6. AXP (native) and MCP (deprecated legacy)

Prefer the CLI when it can run. For protocol-driven, remote, CI, sandboxed, or hosted agents, use **`zenith axp`** — the native AXP 1.0 runtime with a built-in `/mcp` Streamable-HTTP edge:

- **6 meta-tools** for progressive discovery and invocation across all 20 `zenith.*` capabilities (no full schema bloat upfront).
- **Lazy `state://` URIs** (`state://project/summary`, `state://document/source`, `state://document/diagnostics`, `state://document/outline`, `state://document/tokens`, `state://document/history`, `state://selection/active`, `state://editor/sessions`, `state://workspace/files`) with monotonic revision tracking.
- **Content-addressed `ArtifactStore`** for binary and large outputs (`png`, `pdf`, `svg`, `scene`, `html`, `email` with separate `text_artifact` and CID attachment artifacts — never base64-inlined).
- **Workspace-confined lifecycle** (`zenith.workspace.scratch`, `zenith.workspace.candidate`, `zenith.workspace.promote`, `zenith.workspace.finalize` supporting `finalize` | `bundle` | `unbundle`).

## Not implemented

- Brush and stamp definitions.
- An automated critique report. Critique by reading the render.
- A command that writes agent-run or preview logs.
