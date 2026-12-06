# Configuration and CLI Architecture

## Canonical config

The default file is `dbmd.toml`. Configuration uses one named multi-source
shape and one canonical artifact:

```toml
[sources.app]
backend = "postgres"
url = "${DATABASE_URL}"

[sources.local]
backend = "sqlite"
path = "./dev.db"

[sources.local.attachments.analytics]
path = "./analytics.db"

[sources.warehouse]
backend = "duckdb"
path = "./warehouse.duckdb"

[sources.warehouse.attachments.archive]
path = "./archive.duckdb"
read_only = true

[artifact]
profile = "agent"
sources = ["app", "local"]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
[templates]
dir = "templates/dbmd"
```

There is no `[source]` shorthand, YAML config, or `[outputs.<name>]` map.

`artifact.format` is an internally tagged format contract. Native dbmd owns its
optional source organization and has no version. OKF requires exact version
`0.2`. `artifact.destination` declares exactly one physical shape together with
its path:

```toml
# Native directory
format = { kind = "dbmd", source_layout = "nested" }
destination = { directory = "database" }

# Open Knowledge Format
format = { kind = "okf", version = "0.2" }
destination = { directory = "database.okf" }
```

There is no `latest` format version. A destination cannot declare both `file`
and `directory`, and OKF cannot use a file destination.

Raw artifact fields are optional so omission is distinguishable from invalid
explicit input. Parsing normalizes omitted native settings once to dbmd plus
`DATABASE.md`; downstream plans never carry an ambiguous missing format or path.
Explicit OKF still requires both version and directory destination.

Only the OKF format accepts `metadata` and `content`. These literal config-relative
paths identify local knowledge inputs, not connection settings, and do not expand
environment variables. The application preflights them before introspection;
the renderer receives only validated metadata and in-memory authored files.

## Parsing stages

Keep representations distinct:

1. Parsed config preserves optional fields and source table keys.
2. CLI overrides are parsed without mutating config structures.
3. Format/destination compatibility and exact external versions are validated locally.
4. Environment references are identified and expanded into connection-only values.
5. Resolution applies precedence and built-in defaults.
6. Validation produces command-specific plans.

Directional types:

```rust
struct ProjectConfig { /* committed values */ }
struct CliOverrides { /* one-off values */ }
struct ResolvedProject { /* defaults and expanded connections */ }
enum ArtifactPlan { DbmdFile { /* ... */ }, DbmdDirectory { /* ... */ }, OkfBundle { /* ... */ } }
struct RenderPlan { /* selected sources, templates, artifact plan */ }
```

Avoid passing partially resolved config deep into introspection or rendering modules.

## Environment expansion

Support exact `${NAME}` references in committed connection strings and backend fields that may contain secrets. Missing variables fail before connection.

Rules must be simple and documented:

- No shell execution.
- No command substitution.
- No implicit `.env` loading.
- Errors name variables but never expanded values.
- Redacted diagnostics preserve enough non-secret structure to identify a source.

## Selection and precedence

General precedence is CLI, then config, then built-in defaults. Source selection has explicit deterministic semantics documented in [multiple sources](../product/features/multi-source.md).

Canonical commands differ from exploratory commands:

| Command | Output-shaping overrides | Writes canonical artifact |
|---|---:|---:|
| `render` | yes | unless `--stdout` or alternate output is selected |
| `explain` | yes | no |
| `verify` | no | no |
| `doctor` | operational scope only | no |
| `lint` | policy/scope only | no |

`--config` is operational and may apply across commands.

## Shared preflight

Factor common validation while preserving command-specific reporting:

```text
local preflight
  config parses and validates
  source IDs are valid
  selected sources exist and are non-empty
  environment references resolve
  format version, destination shape, and flags are compatible
  template set resolves and required entrypoints exist
  output path is safe for the requested operation

source preflight
  selected source can connect
  backend version is supported
  required introspection queries are permitted
```

Render and verify fail fast enough to avoid partial work. Doctor may continue independent checks to provide a fuller diagnosis.

## Introspection dispatch

Each supported database family exposes a concrete vertical crate under
`crates/backends/`.
The `dbmd-backends` composition crate provides a closed source enum and dispatch
function, without a driver trait:

```rust
pub enum Source {
    Clickhouse(ClickHouseSource),
    Duckdb(DuckDbSource),
    Mariadb(MariaDbSource),
    Mysql(MySqlSource),
    Postgres(PostgresSource),
    Sqlite(SqliteSource),
}
pub fn introspect(source: &Source) -> Result<SourceSnapshot<Catalog>, IntrospectionError>;
```

A generic backend trait is not part of this boundary because application
orchestration needs closed dispatch, not runtime-extensible drivers. The stable behavior is
introspection producing a normalized source envelope around one backend-owned
catalog; dynamic dispatch is not itself a product requirement.

The same composition root owns the internally tagged `SourceConfig` enum while
each backend module owns its committed field struct and concrete source
construction. App supplies project-relative path bases and a value-expansion
closure, so environment policy and required-variable reporting remain
project-level concerns without App destructuring concrete backend fields.

Adapters use synchronous clients. Runtime choice is internal and not part of
the public seam.

## Destination validation

Resolve relative destination paths against a documented project base, normally
the config file's directory. Path overrides replace the effective path without
changing the configured physical shape or format. Normalize lexically and
inspect filesystem state without following a destination-root symlink into an
unsafe location.

Directory replacement rejects repository root, home, `.git`, and other
nonsensical broad targets. Use explicit path and shape types rather than string
comparisons scattered across commands.

The writer treats directory output as fully owned. It must avoid deleting arbitrary paths when config values, symlinks, or relative traversal are involved.

## Application and CLI modules

The CLI parses command-specific values, converts them to application requests, calls one operation, and presents its report or error. It does not read project configuration, connect to databases, render templates, or write artifacts itself.

Application interfaces are operation-oriented and intentionally small:

```rust
pub fn render(request: RenderRequest) -> Result<RenderReport, RenderError>;
pub fn verify(request: VerifyRequest) -> Result<VerifyReport, VerifyError>;
pub fn explain(request: ExplainRequest) -> Result<ExplainReport, ExplainError>;
pub fn doctor(request: DoctorRequest) -> DoctorReport;
```

`dbmd-app` may internally compose:

- Config loader.
- Resolver and validators.
- Source planner.
- Introspection dispatch.
- Snapshot normalization.
- Renderer.
- Artifact writer/comparator.

Application operations decide which capabilities to invoke and return structured
results. CLI commands decide only how to present those results. Explain reuses
resolved plans without database access. Doctor reuses local preflight and only
dispatches introspection when connections are explicitly enabled. This keeps
doctor, verify, and lint from becoming modes of one oversized command function.

## Error taxonomy

Use structured internal errors with user-facing context:

- Config read/parse/schema.
- Missing environment.
- Invalid source or selection.
- Template resolution/compilation/execution.
- Unsafe output path.
- Connection and authentication.
- Unsupported backend version.
- Introspection permission/query.
- Normalization invariant.
- Output write/replace.
- Verification drift.

Credentials are redacted at construction, not through hopeful formatting discipline at the final display seam.

## Path bases

Configured paths, including SQLite and DuckDB database/attachment paths and CLI
output/template overrides, resolve relative to the selected config file.
Configless SQLite and DuckDB paths resolve relative to the process working
directory.
