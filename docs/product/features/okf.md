# OKF Knowledge Bundles

Open Knowledge Format describes a directory of Markdown concepts, structured
YAML frontmatter, navigation, supporting files, and links. It makes database
facts useful alongside business definitions and operational knowledge. It is
not a database protocol, a hosted knowledge service, or a computation runtime.

The exact supported specification and version rules are in
[artifact formats](artifact-formats.md). The executable
[OKF example](../../../examples/workflows/okf/README.md) demonstrates the workflow.

## Configuration

```toml
[artifact]
format = { kind = "okf", version = "0.2", metadata = "knowledge.toml", content = "knowledge" }
destination = { directory = "database.okf" }
```

`metadata` and `content` are optional, literal paths relative to `dbmd.toml`.
They do not expand environment variables. `metadata` points to a TOML file;
`content` points to an authored input directory whose relative paths are copied
into the bundle. Keep authored inputs outside the generated destination. The
destination remains explicit; `database.okf` is this example's choice, not an
OKF discovery convention.

Without these inputs, every backend already contributes catalog concepts:
semantic type, raw object title, supported comments, observed relationships,
`generated.by = "dbmd/<version>"`, and catalog provenance. Connection strings,
credentials, mapped ports, and acquisition timestamps are not provenance.

## Metadata overlays

```toml
[defaults]
tags = ["database"]

[sources.app]
status = "stable"

[concepts."app/tables/main.accounts"]
title = "Application accounts"
description = "One account per organization and email address."
resource = "/references/account-policy.md"
tags = ["identity"]

[[concepts."app/tables/main.accounts".sources]]
id = "account-policy"
resource = "/references/account-policy.md"
title = "Account lifecycle policy"
author = "team:identity"
```

Concept IDs are generated bundle-relative paths without `.md`. Source IDs and
concept targets must exist in the selected catalog output; typos fail instead
of being silently ignored. Authored concepts keep their metadata in their own
frontmatter rather than in catalog overlays.

Precedence is generated facts, then `defaults`, then `sources.<id>`, then the
exact `concepts.<id>`. Present scalar values replace earlier values. Tags merge
uniquely in declaration order. Provenance entries with matching nonempty IDs
replace earlier entries; other entries append. A supplied verification or
parameter list replaces the earlier list. Unknown extension fields are retained,
with later values replacing earlier ones.

Supported optional families include:

- `title`, `description`, `resource`, and string `tags`;
- provenance `sources` with required `resource`, optional `id`, `title`, `author`,
  nonnegative `usage_count`, `last_modified`, and per-source `usage_window`;
- top-level `usage_window`, `generated`, `verified`, `status`, and `stale_after`;
- computation `runtime`, typed `parameters`, `computation`, `executor`, and `attester`;
- custom scalar, sequence, and mapping fields for consumer-specific extensions.

Timestamps require an explicit UTC offset. Usage windows cannot run backward.
Lifecycle states are `draft`, `stable`, or `deprecated`; absence means `stable`
to OKF consumers, without dbmd claiming a review occurred. Provenance IDs and
parameter names must be unique. Format-owned `type`, `okf_version`, and
`dbmd_content_sha256` cannot be replaced by overlays.
Extension mappings use string keys and finite numbers; custom YAML tags and
non-finite numbers are rejected instead of being changed during encoding.

## Trust and evidence

Generation is not verification. dbmd never inserts a human approval, checks a
business definition, or invents observation counts. Actor identities use
`producer/version`, `human:<id>`, or `process:<id>`.

Authored documents may supply `verified` as one `{ by, at }` mapping or a list.
Their exact source bytes are preserved. Authors are responsible for updating
their review evidence when editing those documents.

Generated catalog concepts expose `dbmd_content_sha256`. To attach `verified`
or an explicit `generated.at`, copy that hash into the exact concept overlay:

```toml
[concepts."app/tables/main.accounts"]
content_sha256 = "<64 hexadecimal characters copied from the reviewed output>"
verified = [{ by = "human:reviewer-id", at = "2026-06-25T09:00:00Z" }]
```

The hash covers the concept type, body, relationships, and effective metadata,
excluding review events and `generated.at`. A mismatch stops render and verify
before output replacement. Remove stale evidence, render the changed concept,
review it, then record the new hash and actual event. Broad defaults and source
overlays cannot attach review events. Generated catalog provenance must continue
to identify the current dbmd producer.

`stale_after` is an explicit absolute instant; consumers decide staleness with
`now >= stale_after`. dbmd does not vary generated bytes with wall-clock time.

## Authored knowledge and supporting files

Every authored Markdown concept starts with YAML frontmatter containing a
nonempty string `type`. Types are open: metrics, policies, references, playbooks,
and backend-specific concepts need no dbmd registry. Standard Markdown links may
be relative or start with `/` for the bundle root. External URLs and referenced
resources are retained, never fetched. Broken links can represent unfinished
knowledge and are not an automatic format error.

`index.md` is reserved at every depth: dbmd creates it from the complete inventory
and rejects authored replacements. An authored `log.md` is a reserved update
log, not a concept: no frontmatter, dated `## YYYY-MM-DD` groups, newest first,
without duplicate dates. dbmd does not invent changelog entries.

Non-Markdown assets, including SQL, SVG, images, and consumer code, are copied
byte-exactly. Text stays valid UTF-8; binary assets remain binary. Authored paths
cannot overwrite generated concepts or collide with bundle directories.

## Attested computations

An authored `type: Attested Computation` requires `runtime` and exactly one
computation definition: a single nonempty fenced block under `# Computation`,
or a `computation` path/URL without that inline fence. Optional parameters each
declare `name`, `type`, and `required`. `executor.resource` identifies run
instructions or code; `executor.receipt` names required receipt fields.
`attester.resource` identifies a deterministic consumer-side check.

dbmd packages and validates this contract. It does not run SQL, execute bundled
code, fill parameters, fetch remote computations, verify results, produce
receipts, or act as an attester. Those operations belong to the consuming system.

## Safety, commands, and interoperability

Local inputs are checked before database connections. Symlinks, special files,
unsafe filenames, and overlaps with canonical or overridden output are rejected.
When authored inputs are configured, the canonical destination must also resolve
under `--output`, including its required environment variables, so an override
cannot bypass ownership checks.
Inputs are bounded: metadata at most 1 MiB, each content file 16 MiB, total content
64 MiB, at most 4096 entries, and nesting at most 32 directories.

`render` assembles the complete bundle before atomic replacement. `verify`
compares exact paths and bytes, including authored text and binary assets, and
never rewrites output. `explain` lists configured knowledge inputs and validates
them locally. `doctor` reports their local validity; catalog target existence
and review bindings require introspection during render or verify.

Generated YAML quotes strings explicitly, including YAML 1.1 boolean-like words
and Unicode line separators. Renderer snapshots establish the complete bundle
contract; all six backend integrations cover semantic metadata. A separate Rust
CLI E2E harness sends real generated bundles to the unmodified, pinned official
OKF Python parser in a Testcontainers-managed runtime. It checks parsing,
validation, ordinary round trips, trust normalization, and freshness boundaries.

The pinned upstream serializer has a known round-trip limitation for multiline
strings containing a standalone `---` line. Its initial parser accepts dbmd's
escaped representation without losing the title; the harness distinguishes
that consumer rewrite defect from producer validity. Parser acceptance is not
proof that a consumer executed or attested a computation.
