---
name: create-tests
description: Design, create, change, or audit Rust tests in dbmd. Use whenever test coverage, fixtures, snapshots, test tiers, or test files are touched; do not use merely to execute an unchanged suite.
---

# Create Tests

Test observable contracts at the repository's accepted module seams. Read the
owning product specification, `docs/architecture/testing.md`, and the relevant
Rust testing rules before changing a test.

Before creating or refactoring shared fixtures, factories, scenarios, or
external harnesses, read
[references/test-fixtures.md](references/test-fixtures.md). It owns test-data
organization and Testcontainers lifecycle guidance.

## Coverage matrix

Before code, derive a coverage matrix from the contract rather than the current
implementation. Include every distinct happy path, edge, error, determinism,
safety/redaction, and compatibility behavior that applies.

Sweep the contract for boundaries, empty or missing values, duplicates and
idempotency, ordering, malformed input or catalog values, downstream failure,
partial failure and rollback, backend-specific behavior, and credential
redaction. Include only applicable classes, but do not silently omit a class
because its setup is inconvenient.

| # | Behavior | Class | Preconditions / input | Observable outcome | Layer | Status |
|---|----------|-------|-----------------------|--------------------|-------|--------|
| 1 | renders a selected source | Happy | valid config and schema | exact artifact bytes | Integration | ❌ missing |

Use these statuses:

- `✅ path › test_name` when covered.
- `❌ missing` when coverage remains.
- `⏭️ N/A — reason` only for an explicit, defensible exclusion.

One row represents one independently failing behavior. A test may cover several
rows only when they form one coherent scenario with shared expensive setup and
each outcome remains explicit in the assertions. Split scenarios whose failures
would need different diagnoses.

Make a second pass after implementation. Completion means every row is `✅` or
has a justified `⏭️`; surface the completed matrix in the final response and PR
description. Keep matrices in conversation or a temporary `docs/plan/`
scratchpad, never in durable product or architecture documentation.

## Test layers

Choose the narrowest layer that proves the behavior through its owning
interface.

There is intentional execution overlap, but not responsibility overlap. A
higher layer may traverse lower layers to prove its own observable outcome, but
it does not inherit their exhaustive assertion matrix. Put each assertion at
the narrowest seam that owns it.

| Question | Owning layer |
|----------|--------------|
| Does concentrated parser, state, or semantic translation logic behave correctly? | Unit |
| Do modules in one crate compose through its public API without the application or a database? | Hermetic crate integration |
| Does an adapter faithfully represent the supported database version? | Backend compatibility integration |
| Does the application resolve, dispatch, render, verify, and write safely? | Application integration |
| Does the compiled command expose the correct arguments, status, streams, and filesystem effects? | End-to-end |

### Unit

Place `#[cfg(test)]` modules beside implementation under `src/`. Use unit tests
for parsers, normalization, state transitions, semantic token translation, and
failure branches that require a dependency to return an otherwise impractical
response. Private access is acceptable only when the private behavior itself is
the concentrated module logic. Unit tests own these focused transformations and
invariants; they do not prove that crate, application, or process seams compose.

### Integration

Place integration tests under the owning crate's `tests/` directory and use
only its public interface. Choose one independently runnable subtype:

- **Hermetic crate integration** enters through one crate's public API and owns
  the composition and invariants of that crate's modules. Use isolated local
  resources such as temporary files and templates. Do not depend on a network,
  Docker, credentials, ambient user configuration, the application layer, or a
  connection to a concrete database.
- **Backend compatibility integration** enters through an adapter's public API
  and exercises the exact supported database version using real temporary
  databases or pinned Testcontainers images and real DDL. It owns exhaustive
  backend fidelity: catalog acquisition, semantic normalization, deterministic
  order, render-context mapping, redaction, repeat introspection, supported DDL
  surfaces, and documented exclusions. Backend mocks do not satisfy a
  compatibility row.
- **Application integration** enters through the application API without
  spawning `dbmd`. It owns deep application behavior: configuration loading and
  resolution, safe environment expansion, source selection and ordering,
  backend-specific configuration and dispatch, template and layout selection,
  introspection/render coordination, atomic artifact replacement, preservation
  after failure, drift versus operational failure, credential-free
  explain/doctor behavior, and path or symlink safety. Use local or
  server-backed adapters as the scenario requires. Include one representative
  real-database tracer bullet per backend to prove that backend's distinct
  configuration and dispatch branch, but do not repeat the backend's exhaustive
  DDL or catalog assertion matrix here.

For example, PostgreSQL compatibility integrations exhaustively prove how its
catalog is acquired and represented. A PostgreSQL application integration may
traverse that same adapter, but it proves that PostgreSQL configuration resolves
and dispatches correctly and that the application produces or preserves the
right artifact. The shared execution path is intentional; the asserted
responsibility is different.

Keep backend fixtures and snapshots beside the owning backend crate. A backend
coverage README claims only surfaces backed by executable fixtures or an
explicit documented exclusion.

### End-to-end

Exercise the compiled `dbmd` binary from `crates/cli/tests/`. Assert exit status,
stdout, stderr, artifact bytes, and filesystem effects. Keep this tier focused
on user-visible argument parsing and command coordination. Use representative
workflows to prove the process boundary; backend catalog depth belongs to
backend compatibility integrations and deep application behavior belongs to
application integrations.

Cargo `examples/` binaries are not a test layer. Test user-facing example
projects through application integration or CLI E2E at the product seam they
demonstrate.

## Fault selection

Use a real failure when it is deterministic at the seam: invalid configuration,
unsafe paths, permission failures, authentication rejection, malformed DDL,
connection refusal, container loss, or catalog incompatibility. Preserve real
resources through the path and assert the public error and absence of partial
effects.

When a database cannot emit the malformed value on demand, unit-test the
acquisition decoder with the synthetic row or response. A test that replaces
part of a live backend with a fake is a unit test wearing integration setup;
split the synthetic reaction from the real backend compatibility scenario.

## Fixtures and determinism

- Own resources with RAII guards so cleanup runs after assertion failures.
- Pin database image versions and verify the runtime version before fixtures.
- Make DDL explicit when a default expands from host state, including CPU sets,
  paths, time zones, locale, or server capacity.
- Create isolated temporary repositories and databases. Do not share mutable
  state across tests.
- Run repeat acquisition/rendering when determinism is part of the contract.
- Assert secrets are absent from catalogs, debug output, errors, and Markdown.

### Support ownership

Keep one-off setup in the test and repeated crate-specific builders or scenarios
in that crate's `tests/support/`. Put only genuinely cross-crate
infrastructure in `dbmd-test-support`: isolated test-project filesystem
fixtures, declarative Testcontainers server fixtures, including pinned images,
readiness, endpoints, version checks, isolation, and cleanup, and the
declarative case harness.

Prefer a declarative case for a render outcome or command line a snapshot can
express: `just case-new <group/name> [library|cli]`, edit the inputs, run
`just cases-update`, review the new insta snapshots, and add the case to
`crates/cli/tests/cases/COVERAGE.md`. The harness is format-agnostic; declare
formats as `[[artifact]]` runs and command lines as `[[command]]` entries in
`case.toml` rather than adding format-specific harness code. The coverage
matrix is test-owned and checked against the case tree; it is the one durable
matrix this repository keeps. Keep an imperative test when the
behavior needs overrides, input mutation, symlinks, special files, size limits,
or an assertion of absence such as a secret never being echoed.

A test-project fixture owns a real, disposable directory through
`tempfile::TempDir`. It may provide small path and file-writing conveniences for
`dbmd.toml`, database files, templates, and generated artifacts. Use the real
filesystem for integration and end-to-end behavior; do not introduce an
in-memory filesystem abstraction merely to make tests easier. An in-memory fake
is appropriate only for unit-testing logic whose contract is independent of OS
filesystem semantics.

Keep product-specific configuration builders, DDL, catalogs, expected output,
and assertions in the crate that owns the behavior. Introduce a named scenario
only after multiple tests reuse the same meaningful starting state; do not make
`dbmd-test-support` a general home for convenient test code.

## Assertions and snapshots

Assert small semantic facts directly. Use Insta for rich normalized catalogs,
render contexts, Markdown, CLI output, and error reports where reviewing the
whole diff is valuable. A snapshot does not replace focused assertions for
critical identity, semantic-enum, safety, or redaction invariants.

### Rendering snapshot ownership

For format and rendering behavior, keep one canonical golden at the narrowest
seam that owns the output contract:

- **Unit:** directly assert parsing, typed content, path safety, scalar
  encoding, and other small invariants. Snapshot only a genuinely rich unit
  result.
- **Hermetic renderer integration:** snapshot the complete native or external-
  format artifact, including every relative path and exact text. This is the
  primary format contract.
- **Backend compatibility integration:** snapshot the ordered artifact-path to
  semantic-type manifest. Keep backend-specific Markdown fidelity in the
  backend presentation snapshots.
- **Application integration:** snapshot a representative materialized tree or
  report only when application orchestration, filesystem behavior, or
  cross-layer assembly changes the observable result.
- **End-to-end:** directly assert status and streams, with one representative
  output snapshot when the process boundary adds behavior.

A higher layer may traverse rendering, but it does not duplicate the complete
renderer golden. A format change updates the renderer snapshot and only those
higher-layer snapshots whose owning behavior changed.

CI always uses `INSTA_UPDATE=no`. Update snapshots only through
`just snapshots [backend]`, inspect every diff, and reject ambient host data,
temporary paths, timestamps, unordered collections, or credentials.

## Test shape

- When the filename is not enough, begin the test module with a short comment
  naming the public contract it defends.
- Keep stable constants and file-local helpers above the tests. Group tests by
  owning operation and order them happy path, edge cases, then errors when that
  improves navigation.
- Name the behavior and expected outcome, not the function being called.
- Arrange, act, and assert visibly; comments are optional when the structure is
  already clear.
- Keep one independently failing behavior per test. Parameterize several inputs
  only when setup and assertion shape remain the same.
- Do not branch inside a test to select a case. Loops are appropriate only when
  the collection itself is the observable contract.
- Build expectations from specifications, documented database behavior, or
  worked literals rather than mirroring production code.
- Prefer public results and effects over calls to internal helpers.
- Keep one-off setup inline, repeated crate setup under `tests/support/`, and
  only cross-crate lifecycle infrastructure in `dbmd-test-support`.
- Run independent scenarios safely in parallel; serialize only a proven shared
  resource through the test runner configuration.

### `rstest`

Use `rstest` selectively for homogeneous parameter tables whose named cases
share one setup and assertion shape. Name every `#[case]`; use `#[values]` only
when every Cartesian combination is meaningful. Derive conformance cases from
the production registry when a newly registered member should automatically
gain coverage.

Fixture injection is appropriate only for universal RAII infrastructure whose
setup is irrelevant to the behavior. Keep behavior-driving state explicit.
Treat `#[once]` as immutable suite infrastructure only: database, project,
environment, and output state stays isolated per test. Keep an existing macro
when it expresses heterogeneous Rust types more clearly than type erasure or
artificial parameterization. `rstest` is syntax, not the test architecture;
ordinary constructors and functions remain the default when clearer.

## Workflow

For behavior changes, work red → green one matrix row at a time. Use the root
`justfile` for tier and backend selection. Before completion, run the affected
tier, formatting, strict Clippy, and the smallest complete backend and
application integration slices; use `just check` for the full local gate.
