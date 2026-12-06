# Rendering Architecture

## Boundary

`dbmd-render` is backend-neutral. It owns a versioned presentation envelope,
Markdown escaping, strict MiniJinja execution, common artifact templates, and
in-memory artifact assembly. It does not import `dbmd-core` or any backend
catalog, and it does not enumerate database object families.

Each backend maps its catalog to a `RenderSource`. The source contains opaque
backend-owned serializable data plus a generic directory-object manifest. That
mapping computes qualified names, display-ready facts, backend summaries,
paths, and Markdown-safe values before template execution.

```text
backend Catalog
  → backend render mapping
  → backend presentation data + semantic object manifest
  → RenderSource envelope
  → RenderContext
  → common + selected backend templates
  → format assembly
  → RenderedArtifact
```

## Template ownership

Common templates that contain no database-family assumptions live in
`dbmd-render`, including artifact roots and common object layouts. Templates
whose structure or content depends on a backend live beside that backend under
`backends/<backend>/src/templates/` and use namespaced internal template names.

The compiled backend composition root supplies the manifests required by the
selected sources. This lets template completeness be validated from the
resolved source types before a database connection is opened.

## Custom roots

A custom root remains a complete independent set under ADR-0004. It contains
the common profile entrypoints plus backend files for every backend compiled
into dbmd. `dbmd init-templates` exports that complete tree. Missing files never
fall back to embedded content.

The durable external paths are documented in the
[template product contract](../product/features/templates.md). Internal
MiniJinja names are implementation details.

## Render context

The common context contains stable external backend tags, source identity,
backend template entrypoints, opaque presentation data, and deterministically
ordered object manifests. Each object declares its relative artifact path,
semantic concept type, template, and opaque presentation value. Semantic types
are human-readable, backend-qualified meanings produced explicitly by backend
presentation translation, never inferred from directory names and never raw
vendor catalog codes. The context never contains credentials, connection
settings, environment values, driver handles, or internal errors.

Objects separately carry raw `ObjectMetadata` (title and optional comment) and
observed `ObjectRelationship` entries (semantic relation label and source-relative
target). These values are not recovered from Markdown-escaped presentation data.
Backends own translation and evidence; the format owns YAML encoding, navigation,
and links. Unknown relationship targets are labeled as outside coverage.

`dbmd-render` validates and assembles declared paths without knowing whether an
object is a table, trigger, extension, policy, or a future backend-only concept.
Adding a catalog family changes only the owning backend mapping and templates.

Context version `2` identifies its shape but is not a promise that arbitrary
custom templates remain source-compatible forever. Changes are reviewed through
render-context and Markdown tests.

## Formats and artifacts

The application resolves format and destination into closed variants before
introspection: native dbmd file, native dbmd directory, or an OKF v0.2 bundle.
This makes incompatible combinations unrepresentable at the renderer boundary.

Template execution and text-format assembly use `String`. The final
`RenderedArtifact` is either one `ArtifactContent` or an ordered map from
validated relative paths to `ArtifactContent`. Content is explicitly
`Text(String)` or `Binary(Vec<u8>)`; its byte view is the only interface used by
materialization and verification.

- Native file format renders all selected backend fragments into one document.
- Native directory format renders a root/source index plus stable object files
  and follows the resolved source-layout policy.
- OKF assembly always source-nests, adds the root version index, and adds
  semantic `type` frontmatter to non-reserved concept documents outside
  template control.

All OKF-specific code lives in `dbmd-render`'s `okf` module. Its `inputs`
submodule reads authored inputs: `OkfKnowledge::load` takes the configured
`metadata` file and `content` tree, bounds every read (file, tree, entry, and
depth limits), rejects symlinks and special files inside the inputs, requires
UTF-8 where OKF needs text, reports metadata TOML errors by position only, and
validates the result into `OkfKnowledge`. The rest of the module validates
typed metadata and authored concepts, applies overlays, binds explicit review
events to semantic content hashes, merges supporting files, and creates
progressive indexes. Native rendering does not consume OKF knowledge.

The application owns only format-neutral policy. `dbmd_app::load_artifact_inputs`
is the one entry point shared by render, verify, explain, and doctor: it asks
the plan for the paths its format reads (`ArtifactPlan::input_paths`), lets the
output module reject symlinked path components and any overlap with the
canonical or effective destination (`output::validate_inputs`), then asks the
plan to load its format's inputs (`ArtifactPlan::knowledge`). A missing input
ends the ownership check so the format reports it in its own terms. Errors
surface as `ArtifactInputError`: `Ownership` from the output module or `Okf`
from the format.

`RenderFormat::Okf` borrows the loaded `OkfKnowledge`, so no OKF render can be
requested without the knowledge it merges; `ArtifactPlan::render_format` binds
it. `OkfKnowledge::default()` is the valid empty input: it stands for an
unconfigured knowledge source, decided from the configuration's absent
`metadata` and `content` paths. A configured input that is missing or invalid
is an error, never a fallback to empty knowledge, and inputs are never
discovered implicitly.

The YAML boundary quotes strings for both YAML 1.1 and 1.2 consumers. Optional
metadata uses typed fields; consumer extensions remain YAML values. Filesystem
writing, network access, SQL execution, clocks, and attestation runtimes never
enter format assembly; bounded reads of declared inputs happen before it.

Format assembly finishes completely in memory before output replacement. The
application owns stdout, atomic file/tree replacement, and exact byte/file-set
comparison. The renderer never owns canonical filesystem policy.

## Determinism and safety

- Catalog and context collections are ordered before templates execute.
- Templates use strict undefined behavior and no nondeterministic functions.
- Markdown tables escape catalog-provided pipes and line breaks.
- Code fences expand around stored SQL containing backticks.
- Generated paths use encoded safe components and reject absolute/traversal
  forms.
- Artifacts contain no acquisition timestamps or connection details. Explicit
  authored timestamps are stable inputs, not clock-derived output. External
  version metadata appears only when the selected format contract requires it.
