# Render

## Purpose

`dbmd render` produces an agent-readable artifact from current database structure. A plain invocation uses the canonical project contract in `dbmd.toml` and replaces the configured output.

## Configured usage

```sh
dbmd render
dbmd render --config path/to/dbmd.toml
```

Resolution order is:

1. CLI overrides.
2. Project configuration.
3. Built-in optional defaults.

Output-shaping overrides are permitted for one-off renders. They do not redefine
what a subsequent plain `dbmd verify` checks.

The override contract includes `--config`, repeated `--source`, `--output`,
`--stdout`, and `--template-root`.

## One-off usage

A developer should be able to try dbmd without first creating a config file:

```sh
dbmd render --backend sqlite --path ./dev.db --output DATABASE.md
dbmd render --backend duckdb --path ./warehouse.duckdb --stdout
```

Configless one-off rendering is available for file-backed SQLite and DuckDB.
Server-backed sources use named project configuration so credentials and
backend-specific fields have one canonical shape. Backend-specific connection
arguments are mutually exclusive with conflicting configured source selection.
Validation occurs before opening a database connection.

## Preflight

Before introspection, render validates:

- Config syntax and schema.
- Source IDs and selected source existence.
- Non-empty source selection.
- Required environment variables.
- Backend-specific connection fields.
- Format and destination compatibility, including exact external versions.
- Template root, selected profile, and required entrypoints.
- Output path safety.

Connection and introspection errors remain distinct from local preflight failures.

## Source selection and order

The [multiple-sources specification](multi-source.md#selection) owns source identity, selection precedence, validation, and deterministic ordering. Render applies that resolved order without reinterpretation.

## Output destinations

`--stdout` is valid only when the resolved artifact is one native dbmd file. It
does not change the selected format or physical shape.

Without `--stdout`, render writes to the resolved output path:

- A native file destination renders one Markdown file.
- A native directory destination renders a complete object-oriented tree.
- An OKF destination renders a versioned, source-nested directory bundle.

The [artifact-format specification](artifact-formats.md) owns each format's
configuration, compatibility, and organization rules.

Missing parent directories are created after path validation.

## Artifact ownership and safety

A configured output file is dbmd-owned and may be replaced unconditionally. A directory output is fully dbmd-owned and must not contain user-maintained files.

Render refuses dangerous or nonsensical directory paths, including:

- Empty paths, `.`, `..`, or `/`.
- The repository root.
- The user's home directory.
- `.git` or a path inside `.git`.
- A symlink used as the output root.

Render does not prompt before replacing a valid configured destination. Prompts would make automation inconsistent; the committed config is the authorization boundary.

Writes are best-effort atomic:

- A file is rendered to a temporary sibling and renamed over the destination.
- A directory is rendered to a temporary sibling tree and swapped into place only after successful generation.

Failure before replacement must leave the previous canonical artifact intact when the platform permits it.

## Default content

The default `agent` profile includes supported instances of:

- Sources and namespaces.
- Tables, columns, comments, constraints, and indexes.
- Views, materialized views, functions, enums, and extensions where supported.
- Fully qualified foreign-key targets and actions.
- Backend facts that affect query shape or performance.

Examples include SQLite generated columns and `WITHOUT ROWID`; PostgreSQL index
predicates and row-level security; ClickHouse engines, keys, TTLs, codecs, and
settings; MySQL functional/invisible indexes and generated columns; MariaDB
sequences and system-versioned tables; and DuckDB attached catalogs, macros,
types, sequences, and extensions.

Committed artifacts exclude timestamps, hashes, dbmd versions, and generated-by
headers by default. The required external OKF version is the only default
format metadata. Source identity appears as schema context when the selected
format requires disambiguation or stable nesting.

## Determinism

Normalization establishes stable source, namespace, object, column, constraint, index, and backend-map order before rendering. Templates must not depend on database catalog row order or hash-map iteration.

Repeated renders of unchanged structure, configuration, profile, and templates must be byte-identical.

## Errors

Errors identify the owning stage:

- Configuration.
- Environment expansion.
- Validation.
- Connection.
- Introspection.
- Normalization.
- Template loading or execution.
- Output writing.

Messages should name the source and relevant path without printing credentials.
