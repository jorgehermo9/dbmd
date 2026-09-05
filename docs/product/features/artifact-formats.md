# Artifact Formats

## Purpose

Every dbmd project declares one canonical artifact by selecting a format and a
compatible destination. The format defines the document or bundle convention
and its internal organization. The destination pairs a physical shape with its
path.

```toml
[artifact]
sources = ["app"]
profile = "agent"
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
```

The destination declares exactly one of `file` or `directory`. An empty
destination or one containing both keys is invalid. Shape and path therefore
cannot diverge when users change formats or organization.

## Native dbmd

The native format is flexible, agent-readable Markdown rather than a stable
machine interchange contract. It is intentionally unversioned.

```toml
format = { kind = "dbmd" }
destination = { file = "DATABASE.md" }
```

Native dbmd accepts file and directory destinations. Its optional
`source_layout` is `auto` by default and accepts `nested`; the
[multiple-sources specification](multi-source.md) defines those semantics. A
native `version` field is invalid.

## Open Knowledge Format v0.2

OKF is an external machine-readable bundle convention and therefore requires
an exact supported version:

```toml
format = { kind = "okf", version = "0.2" }
destination = { directory = "database.okf" }
```

dbmd implements OKF v0.2 as defined by the [official specification pinned at
revision `62432a095456147ee71e70ac6e4dc0d2dea3ac30`](https://github.com/GoogleCloudPlatform/knowledge-catalog/blob/62432a095456147ee71e70ac6e4dc0d2dea3ac30/okf/SPEC.md).
The pin is part of dbmd's conformance claim because upstream has no tagged v0.2
release and may edit the versioned document in place.

OKF accepts a directory destination only. There is no `latest` alias and no
implicit version. Unsupported versions, missing versions, native-only format
fields, and file destinations fail during local preflight before any database
connection.

The generated bundle has these invariants:

- Root `index.md` declares `okf_version: "0.2"` in YAML frontmatter.
- Every source is nested beneath its stable source ID, even for one source.
- Root and source `index.md` files are reserved indexes, not concepts.
- Every other generated Markdown file has non-empty, backend-qualified semantic
  `type` frontmatter, such as `SQLite Table` or `PostgreSQL View`.
- Backend-owned Markdown bodies preserve the full supported database semantics.
- Source order in the root index follows the resolved artifact selection.
- Timestamps, lifecycle state, `log.md`, connection resources, endpoints,
  credentials, and other volatile or sensitive optional metadata are omitted.

Unknown OKF types and optional fields are not emitted speculatively. dbmd adds
only stable facts it can support from its normalized catalogs.

## Templates and conformance

Templates continue to own backend-specific Markdown presentation. Format
assembly owns required OKF frontmatter and reserved bundle structure, so a
custom template cannot accidentally omit the selected OKF version or a concept
type. Custom template roots remain complete sets under the normal template
contract.

## Materialization and verification

Current format implementations assemble valid UTF-8 text. The completed
artifact retains an explicit text content kind until its byte view reaches the
filesystem writer or exact verifier. This keeps text assertions non-lossy while
allowing future formats to contain binary files.

Verification compares exact relative paths and exact bytes for both native
directories and OKF bundles. `--stdout` is available only for native file
artifacts; directory artifacts have no implicit serialization.
