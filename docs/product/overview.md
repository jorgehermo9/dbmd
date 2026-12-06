# Product Overview

## Thesis

dbmd is a Rust CLI that generates an agent-readable artifact representing live database structure. The canonical artifact is committed beside application code so agents and humans can inspect the current schema without replaying migrations or querying the database during every coding task. Native dbmd Markdown and versioned Open Knowledge Format bundles are first-class artifact formats.

The core product is not generic database documentation. It is database context optimized for code agents, with enough precision and stability for humans to review schema changes in pull requests.

## Problem

Code agents commonly learn database structure through weak sources:

- Migrations require reconstructing final state and may diverge from reality.
- Live queries consume turns, require credentials, and reduce repeatability.
- Raw schema dumps are accurate but noisy and poorly shaped for context windows.
- Human-oriented documentation is often stale or omits backend behavior that affects query correctness.

The missing artifact is an accurate, deterministic, reviewable, searchable, and compact representation of current database structure.

## Positioning

`tbls` is strong prior art and overlaps with the basic documentation use case. dbmd should not win by reproducing every `tbls` feature. It should focus on agent-first navigation, explicit backend semantics, compact output, and a complete generate–commit–verify–consume lifecycle.

Native tools such as `pg_dump --schema-only`, SQLite `.schema`, and ClickHouse `SHOW CREATE TABLE` are valuable metadata sources but are not the final agent-oriented artifact.

Plain committed files are the product boundary. They work with ordinary file
tools, code review, and CI without requiring a live service during agent tasks;
a live MCP server is outside this product contract.

## Target users

- Developers using code agents in applications backed by real databases.
- Teams that want `DATABASE.md` or a `database/` directory beside `README.md`, design docs, and agent instructions.
- Reviewers who want schema changes to produce clean pull-request diffs.
- Agent authors who need deterministic database context.

## Product principles

### Agent-readable first

Output should minimize context-window cost while preserving facts that affect correctness or performance.

### Explicit over inferred

Agents should not have to infer backend defaults when dbmd can state the effective behavior. Observed, effective, and unknown facts remain distinguishable.

### Determinism is a feature

The canonical artifact is committed. Stable ordering, formatting, paths, and comparison behavior are product requirements.

### Canonical config is the project contract

Committed configuration defines one canonical artifact. CLI flags support exploration and one-off alternatives without expanding the persistent project contract.

### Start narrow and go deep

A backend is useful only when dbmd preserves enough semantics to prevent common
wrong assumptions. Each backend adapter is scoped by explicit fixture-backed
coverage.

### Complete the lifecycle

The product includes initialization, generation, verification, CI integration, and agent-consumption guidance. Rendering alone does not keep an artifact fresh or teach agents to use it.

## Goals

- Generate native Markdown or a versioned OKF bundle from actual current database structure.
- Preserve backend-specific semantics that affect correctness or performance.
- Produce deterministic output suitable for git diffs and CI verification.
- Keep secrets out of committed configuration.
- Support embedded defaults and complete custom template sets.
- Support multiple named sources while maintaining one canonical artifact.
- Keep artifact format, physical destination, and format-owned organization explicit and compatible.
- Provide a practical adoption and maintenance path.

## Non-goals

- Replace migration tools.
- Become a live MCP server.
- Reimplement every feature of existing database-documentation tools.
- Put volatile production statistics in the primary schema artifact by default.
- Pretend every backend fits one universal SQL dialect or namespace model.
- Guarantee a stable custom-template context before that compatibility surface is explicitly versioned.

## Canonical workflow

```sh
dbmd init
dbmd render
dbmd verify
```

- `init` creates safe-to-commit configuration and optional integration files.
- `render` resolves the selected sources, introspects them, and replaces the canonical artifact.
- `verify` renders to a temporary location and fails when the committed artifact differs.

`explain` reports local resolution, `doctor` diagnoses operational readiness,
and `lint` evaluates schema policy. Each responsibility
has a separate specification under [features](features/README.md).

## Default product shape

- Configuration file: `dbmd.toml`.
- Canonical output: one configured artifact.
- Default format: native, unversioned `dbmd`.
- Default destination: `{ file = "DATABASE.md" }`.
- Optional external format: exact OKF v0.2 in a directory destination.
- Default profile: `agent`.
- Source model: one or more named connection-backed sources.
- Template model: embedded defaults or a complete custom template set.
- Verification model: byte-for-byte files and file-set comparison.
- Native artifact metadata: schema context only by default; no timestamps,
  fingerprints, or generated-by headers. OKF adds stable producer/provenance and
  content-binding metadata, and accepts explicit curated knowledge without
  inventing verification, usage statistics, or acquisition timestamps.

## Success criteria

- A developer can render a useful local SQLite database artifact in under five minutes.
- A code agent can answer ordinary schema questions by reading the artifact without database access.
- Pull requests show stable, comprehensible changes when the database structure changes.
- Backend-specific output prevents obvious wrong assumptions, especially around keys, engines, generated values, and namespace behavior.
- A project can install drift checking and agent instructions without designing its own lifecycle.
