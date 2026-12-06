# Testing Strategy

## Goals

Tests must prove semantic fidelity, deterministic output, safe filesystem behavior, and actionable command failures. Happy-path struct construction alone is insufficient for a database-introspection product.

## Test taxonomy

Test layers describe the seam and confidence being exercised. They are not
synonyms for runtime cost, fixture technology, or CI jobs.

- **Unit tests** live beside implementation under `src/` and concentrate on
  internal logic such as parsing, normalization, semantic translation, and
  otherwise impractical dependency outcomes.
- **Integration tests** live under an owning crate's `tests/` directory and use
  its public interface. The integration layer has three independently runnable
  subtypes:
  - **Hermetic crate integrations** compose modules with local resources such
    as temporary files and templates, excluding the application and concrete
    backend crates.
  - **Backend compatibility integrations** exercise an adapter against the
    exact supported database version using real DDL and catalog queries.
    Temporary embedded databases and Testcontainers servers differ only in
    execution requirements.
  - **Application integrations** exercise the application API without routing
    through the CLI, using local or server-backed adapters as the scenario
    requires.
- **End-to-end tests** execute the compiled `dbmd` binary and assert its process
  status, output streams, artifact bytes, and filesystem effects.

Snapshots are an assertion technique used within these layers, not a separate
test layer. CI may colocate a server-backed application integration with the
matching backend compatibility integration to reuse one compilation graph.

## Test layers

Each crate is tested at its public interface. Unit tests cover concentrated internal domain behavior; integration tests prove the behavior of the crate as a module. Tests should not expose internal seams solely to reach implementation details.

### Core envelope tests

Use focused unit tests for real domain behavior:

- Source-ID validation.
- Source envelope construction.
- Selected source order.
- Empty and duplicate source rejection.

Avoid tests that only repeat field assignment or serde derives.

Core integration tests exercise `DatabaseContext<C>` invariants without a
database, template, filesystem dependency, or concrete backend catalog.

### Config tests

Table-driven tests cover:

- Valid native-file, native-directory, and OKF-bundle TOML.
- Source-ID validation.
- Missing, duplicate, and empty selection.
- CLI/config/default precedence.
- Environment expansion and redaction.
- Format/version/destination and flag incompatibilities.
- Destination-path resolution without shape changes.

### Backend compatibility integrations

Introspection uses real databases where practical:

- SQLite temporary files in normal test runs.
- DuckDB temporary files in normal test runs.
- PostgreSQL, ClickHouse, MySQL, and MariaDB containers in opt-in compatibility
  suites.

Mock catalog rows may isolate normalization edge cases, but they do not replace real catalog compatibility tests. SQLite integration tests execute `.sql` fixtures against temporary databases and snapshot the normalized `SourceSnapshot`, independently of Markdown rendering.

### Render-context tests

Snapshot the stable context separately from Markdown. This distinguishes
semantic/model regressions from presentation changes.

### Golden Markdown tests

Golden fixtures cover complete artifacts for each meaningful
profile/format/backend combination. Review output changes as product changes,
not mechanical snapshot updates. OKF coverage additionally checks reserved
indexes, exact version frontmatter, semantic concept types, source-nested path
stability, and preservation of backend Markdown bodies.

Include difficult content:

- Composite keys and foreign keys.
- Expressions and partial indexes.
- Pipes, backticks, newlines, Unicode, and long comments.
- Empty sections.
- Name collisions across namespaces and sources.
- Observed, effective, absent, and unknown facts.

Renderer integration tests construct presentation values directly. Backend
integration tests separately prove the catalog-to-render-context mapping. This
keeps presentation tests fast and prevents `dbmd-render` from depending on
backend catalogs.

### Application integration tests

Application tests exercise the complete operation interface without routing through Clap:

```text
dbmd.toml + SQLite .sql fixture
  → app::render
  → deterministic DATABASE.md
```

The comprehensive SQLite application fixture covers tables, columns, primary
and foreign keys, indexes, views, generated columns, strict tables, and
`WITHOUT ROWID`. Focused cases cover config resolution, environment expansion,
source selection, failure preservation, and atomic replacement.

### Filesystem tests

Use isolated temporary repositories to verify:

- Atomic single-file replacement.
- Directory replacement removes stale generated files.
- Render preserves previous output after pre-replacement failure.
- Dangerous paths and symlink output roots are rejected.
- Verify never changes the canonical artifact.
- Added, modified, deleted, and unchanged comparison states.

### End-to-end tests

Exercise the compiled binary through the CLI crate's `tests/e2e.rs` target for:

- Help and version output.
- Exit codes by failure category.
- Stdout versus file output.
- Compact verify summaries and complete diff mode.
- Credential redaction.
- Credential-free explain output and render-override precedence.
- Doctor's local default, explicit connection mode, all-source scope, and exit status.
- Agent-instruction preview and explicit safe file update.
- Representative OKF render, verify, unsupported-version, and incompatible-destination behavior.
- Omitted native defaults through actual render, verify, explain, doctor, and
  output override invocations; invalid explicit values must not fall back.

`tests/okf_interop.rs` owns the independent-consumer E2E seam. Rust tests drive
the real CLI and pass complete bundles to the unmodified official OKF parser,
pinned with its license and provenance under the test support directory.
Testcontainers owns a digest-pinned Python runtime with hash-locked PyYAML.
Provisioning uses cached image layers; the consumer runtime has networking
disabled. `just test-e2e-okf` and its CI lane run that seam explicitly; `just test`
includes it. No Python package manager or runtime is required on the host.

Recipes select Cargo build targets as well as nextest test filters. Unit runs
build library/binary targets only; backend-specific application and example runs
build their named integration targets. This prevents unrelated test executables
from being linked repeatedly for each optional backend feature combination.

Consumer checks include required frontmatter, semantic values, trust-event
normalization, explicit freshness boundaries, computation packaging, ordinary
round trips, and producer rejection controls. Keep upstream parser failures
distinct from defects in its own serializer; document and pin demonstrated
consumer limitations without patching vendored code to make a test pass.

End-to-end tests remain deliberately focused on command coordination. Domain,
introspection, rendering, configuration, and filesystem depth belong to their
owning module rather than being retested exhaustively through the binary.

## Test directory structure

Use Cargo integration-test directories within the owning crate rather than a workspace-root `tests/` directory:

```text
crates/core/tests/
crates/backends/sqlite/tests/
  fixtures/<case>/schema.sql
  snapshots/
crates/backends/postgres/tests/
  fixtures/<case>/schema.sql
  snapshots/
crates/backends/clickhouse/tests/
  fixtures/
  snapshots/
crates/backends/mysql/tests/
  fixtures/
  snapshots/
crates/backends/mariadb/tests/
  fixtures/
  snapshots/
crates/backends/duckdb/tests/
  fixtures/
  snapshots/
crates/backends/composition/tests/
crates/render/tests/
  snapshots/
crates/app/tests/
  fixtures/sqlite/<case>/schema.sql
  fixtures/sqlite/<case>/dbmd.toml
  fixtures/postgres/<case>/schema.sql
  snapshots/
crates/cli/tests/e2e.rs
crates/cli/tests/cases.rs
crates/cli/tests/cases/
  COVERAGE.md
  <group>/<case>/
    case.toml
    dbmd.toml, schema/<source>/*.sql, authored inputs
    <run>.artifact.snap, <run>.error.snap, <name>.cli.snap, <name>.effects.snap
```

Shared helpers stay local to the owning crate until genuine cross-crate duplication justifies a test-support crate.

### Test setup ownership

Test setup uses ordinary Rust types and functions rather than a repository-wide
factory framework:

- One-off behavior-driving setup stays visible in the test.
- Repeated setup within a crate lives under that crate's `tests/support/`.
- `dbmd-test-support` owns only cross-crate infrastructure: isolated
  temporary project trees, real-server Testcontainers fixtures, and the
  declarative case harness behind its `cases` feature.
- Named scenarios represent meaningful starting states reused by several
  tests; they are composed from factories rather than forming a hierarchy.

`rstest` is used selectively for named homogeneous case tables. Stateful
database, project, and output fixtures remain isolated per test; suite-wide
fixtures never own mutable state.

Cargo `examples/` binaries are not a test layer. Rustdoc doctests are not part
of the gate because dbmd is delivered as a binary rather than a public Rust
library.

### Executable example acceptance

Projects under `examples/` are user-facing executable documentation. Their
test-only manifest and application-integration harness live under
`crates/app/tests/examples/`; examples do not contain CI metadata. The manifest
maps sources to readable schema directories and marks exceptional lifecycle or
CLI checks. An inventory conformance test requires every runnable example to be
registered and every registration to resolve to a complete project.

Every example exposes `just render`, `just verify`, and `just down`. Embedded
databases are recreated from committed SQL. Server examples mount those same
SQL directories read-only into exact-version Compose services for humans, while
CI applies them through the shared Testcontainers fixtures. Documentation and
verification therefore cannot acquire separate schemas.

Examples keep their committed artifacts as real files and are checked by dbmd
itself: the harness copies an example, creates its databases, and requires
`verify` to report the committed output fresh. The shared artifact checks then
require a byte-identical second render, no credentials, mapped endpoints, or
temporary paths, and read-only drift detection for every configuration.
`just examples-update` regenerates the committed output by running each
example's own `just render` with the freshly built binary. The examples harness
adds only documentation rules: inventory, README, Just recipes, schemas, and
Compose contracts. Example cases remain
application integrations; the SQLite quickstart additionally crosses the
compiled CLI boundary as one representative E2E case. The full six-backend
showcase runs in its own CI lane because execution cost does not redefine its
test layer. A zero-container SQLite workflow demonstrates and verifies the OKF
v0.2 bundle contract.

### Declarative cases

`crates/cli/tests/cases/` holds format-agnostic project cases, one generated
test per folder. A folder holds `case.toml`, real project inputs, and the insta
snapshots its operations record. `case.toml` (unknown keys are errors) declares
a summary, the interface (`library` or `cli`), sources with schema directories
and optional database paths, a literal environment, and two kinds of
operations:

- `[[artifact]]` render runs, each replacing the `[artifact]` table of the base
  configuration, so one case can render several formats; with no runs and no
  commands the configuration renders unchanged as run `default`. `expect`
  (`artifact` or `error`) applies to every render run.
- `[[command]]` command lines (CLI cases only) with their required exit
  `status`.

The harness never interprets a format. It copies the case to a temporary
project, creates embedded databases from their schemas, drives the declared
interface, and asks it where the artifact was written. Every observation is an
insta snapshot stored beside `case.toml`: `<run>.artifact` serializes the
artifact tree format-agnostically (text verbatim under `── path ──` headers,
binary as size and SHA-256); `<run>.error` holds a library diagnostic;
insta-cmd records `<run>.render` and `<name>.cli` with exit code, stdout, and
stderr; `<name>.effects` lists the files a command added, changed, or removed.
insta filters redact the temporary project root and environment values.

The harness adds only checks insta cannot express: a successful render must
verify fresh, render byte-identically again, leak no environment, temporary
path, or credential value, and report an edited output file as drift without
rewriting it; a failed render must leave the project unchanged; a command must
exit with its declared status. Examples reuse the same artifact checks.

The suite lives in the CLI package because only it can drive both the
application library and the compiled binary. `rstest` `#[files]` discovers
folders and `crates/cli/build.rs` recompiles the target when the tree changes.
`just case-new <group/name> [library|cli]` scaffolds a case,
`just cases-update` accepts snapshot changes and deletes unreferenced ones, and
`just test-cases` checks with `--unreferenced=reject`, as the CLI test tier does
in `just check`. `COVERAGE.md` maps features to the cases that cover them per
interface, marks justified `n/a` cells, and is checked against the tree. Keep
imperative tests for behavior a snapshot cannot express: overrides, input
mutation, symlinks, special files, size limits, and properties asserted by
absence.

Use Insta for structural and Markdown snapshots. Commit `.snap` files, review
changes intentionally with `cargo insta review`, and run CI with snapshot
updates disabled. Prefer ordinary assertions when a value is small enough to
understand more clearly without a snapshot.

Snapshot rendered output at the seam that owns the contract:

- Renderer integrations own the complete file map and text for each artifact
  format. These are the canonical native dbmd and OKF format snapshots.
- Backend compatibility integrations own the ordered artifact-path to semantic-
  type manifest. Backend Markdown remains covered by the backend's existing
  focused presentation snapshots.
- Application integrations snapshot materialized trees, drift reports, or
  orchestration output only when filesystem or cross-layer behavior changes the
  observable contract.
- CLI E2E tests snapshot process output or one representative generated artifact
  only when the process boundary adds behavior; they do not duplicate every
  renderer snapshot.
- Unit tests use direct assertions for path validation, encoding, frontmatter
  escaping, and other small invariants.

A format change therefore updates one complete renderer snapshot and only the
additional layer snapshots whose own observable contracts changed.

## SQLite fixture matrix

At minimum, create databases covering:

- Ordinary rowid table.
- Composite primary key.
- Foreign key with update/delete actions.
- Unique, partial, and expression indexes.
- Generated/hidden columns.
- Strict table.
- `WITHOUT ROWID` table.
- View with multiline definition.
- Attached database or explicit `main` namespace behavior.
- SQLite version capability detection.

## Determinism checks

Every golden test renders the same snapshot at least twice or otherwise asserts stable bytes. Introspection tests deliberately create objects in non-sorted order and expect canonical ordering in the resulting source snapshot.

No generated artifact contains current time, temporary paths, nondeterministic map order, catalog row order, or environment-specific connection details.

## Quality gates

Use the root `justfile` as the executable testing interface:

```sh
just test-unit
just test-integration
just test-integration-hermetic
just test-integration-backend
just test-integration-application
just test-e2e
just test-examples
just check
```

`just test` and `just check` accept an optional backend selector; omission means
the complete workspace. `cargo-nextest` selects unit and integration binaries by
Cargo target kind, package, and owning test binary.

Server-backed suites require Docker. The complete `just test` gate includes
them; their integration-test binaries own pinned containers and can also be
run independently while iterating:

```sh
just test-integration-backend postgres
just test-integration-backend clickhouse
just test-integration-backend mysql
just test-integration-backend mariadb
just test-integration-backend duckdb
```

Use `just test-integration <backend>` when both the compatibility and
application integration slices should run. `just test <backend>` remains the
complete selected-backend workflow. Nextest keeps tests within each server
family serialized while CI runs different families in parallel. Retries are
disabled so intermittent failures remain visible.

The shared lifecycle implementation lives in `crates/test-support`. PostgreSQL,
ClickHouse, MySQL, and MariaDB servers start declaratively through
Testcontainers with exact image tags, explicit readiness conditions, runtime
version checks, mapped endpoints, isolated case state where supported, and
RAII teardown. No integration suite relies on shell-managed or persistent
ambient containers. Fixture SQL, assertions, and snapshots remain in the crate
whose public seam they test. Catalog coverage is documented beside every
adapter in its `README.md`.

## CI execution lanes

CI lanes model execution cost and compilation graphs rather than redefining the
test taxonomy:

- **Quality** runs formatting, strict all-target/all-feature Clippy, and
  workflow validation.
- **Tests / Local** runs unit tests, hermetic crate integrations, SQLite and
  DuckDB compatibility integrations, local application integrations, and CLI
  E2E tests in one job so local build artifacts are reused.
- **Tests / Integration / Backend / _name_** matrix jobs run each server
  backend's compatibility integration and matching application integration in
  parallel.
- **Tests / Integration / Application / Full example** composes all six
  backends and verifies the native file and directory artifacts from one
  example project.
- **CI** is the stable aggregate status for branch protection.

Every Rust lane has a distinct dependency cache because its enabled features
and compilation products differ. Pull requests restore trusted default-branch
caches; only successful `main` pushes save them. Obsolete runs for the same ref
are cancelled, matrix fail-fast is disabled, and every job has an explicit
timeout.
