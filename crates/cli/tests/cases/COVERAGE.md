# Case coverage matrix

Every case folder appears here, and every link resolves to a case;
`coverage_matrix_names_every_case_and_only_existing_cases` in `../cases.rs`
fails otherwise. `n/a` cells state why a second interface adds nothing;
any **gap** is missing coverage.
Add a case with `just case-new <group/name> [library|cli]`.

## Formats

| Feature | Library | CLI |
|---|---|---|
| dbmd file, auto layout | [`formats/single-source`](formats/single-source/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| dbmd file, nested layout | [`formats/single-source`](formats/single-source/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| dbmd directory, auto layout | [`formats/single-source`](formats/single-source/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| dbmd directory, nested layout | [`formats/single-source`](formats/single-source/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| OKF 0.2 bundle | [`formats/single-source`](formats/single-source/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| Several formats in one case | [`formats/single-source`](formats/single-source/case.toml)<br>[`knowledge/not-configured`](knowledge/not-configured/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| Auto layout with several sources nests them | [`formats/multi-source`](formats/multi-source/case.toml) | [`formats/cli-multi-source`](formats/cli-multi-source/case.toml) |
| Omitted [artifact] defaults | [`formats/default-artifact`](formats/default-artifact/case.toml) | [`formats/cli-default-artifact`](formats/cli-default-artifact/case.toml) |

## Format errors

| Feature | Library | CLI |
|---|---|---|
| Unsupported format version | [`formats/okf-unsupported-version`](formats/okf-unsupported-version/case.toml) | n/a |
| Format incompatible with destination | [`formats/okf-file-destination`](formats/okf-file-destination/case.toml) | n/a |
| Empty OKF input path | [`formats/okf-empty-input-path`](formats/okf-empty-input-path/case.toml) | n/a |
| Unknown format kind | [`formats/unknown-kind`](formats/unknown-kind/case.toml) | n/a |
| Unknown source layout | [`formats/unknown-source-layout`](formats/unknown-source-layout/case.toml) | n/a |
| Destination without file or directory | [`formats/destination-empty`](formats/destination-empty/case.toml) | n/a |
| Destination with file and directory | [`formats/destination-conflicting`](formats/destination-conflicting/case.toml) | n/a |
| Unknown [artifact] key | [`formats/unknown-artifact-key`](formats/unknown-artifact-key/case.toml) | n/a |

n/a (CLI): The CLI reports every library error the same way; representative error cases: `knowledge/cli-metadata-missing`, `cli/render/missing-config`.

## Sources

| Feature | Library | CLI |
|---|---|---|
| SQLite display_name | [`sources/sqlite-display-name`](sources/sqlite-display-name/case.toml) | n/a |
| SQLite attachments | [`sources/sqlite-attachments`](sources/sqlite-attachments/case.toml) | n/a |
| DuckDB | [`sources/duckdb`](sources/duckdb/case.toml) | [`sources/cli-duckdb`](sources/cli-duckdb/case.toml) |
| DuckDB attachments | [`sources/duckdb-attachments`](sources/duckdb-attachments/case.toml) | n/a |
| Mixed backends in one artifact | [`sources/mixed-sqlite-duckdb`](sources/mixed-sqlite-duckdb/case.toml) | n/a |
| [artifact] sources selection and order | [`sources/selection-order`](sources/selection-order/case.toml) | n/a |

n/a (CLI): Source handling sits below both interfaces; `sources/cli-duckdb` and every SQLite CLI case prove CLI dispatch for each embedded backend.

## Configuration

| Feature | Library | CLI |
|---|---|---|
| Environment expansion | [`sources/environment-path`](sources/environment-path/case.toml) | n/a |
| [templates] dir | [`config/templates-dir`](config/templates-dir/case.toml) | n/a |

n/a (CLI): Configuration resolution sits below both interfaces; `cli/render/template-root` covers the CLI template flag.

## Source errors

| Feature | Library | CLI |
|---|---|---|
| postgres URL variable unset | [`sources/postgres-url-unset`](sources/postgres-url-unset/case.toml) | n/a |
| clickhouse URL variable unset | [`sources/clickhouse-url-unset`](sources/clickhouse-url-unset/case.toml) | n/a |
| mysql URL variable unset | [`sources/mysql-url-unset`](sources/mysql-url-unset/case.toml) | n/a |
| mariadb URL variable unset | [`sources/mariadb-url-unset`](sources/mariadb-url-unset/case.toml) | n/a |
| SQLite database missing | [`sources/sqlite-missing-database`](sources/sqlite-missing-database/case.toml) | n/a |
| SQLite reserved attachment namespace | [`sources/sqlite-attachment-reserved`](sources/sqlite-attachment-reserved/case.toml) | n/a |
| Unknown backend | [`sources/unknown-backend`](sources/unknown-backend/case.toml) | n/a |
| Unknown source key | [`sources/unknown-source-key`](sources/unknown-source-key/case.toml) | n/a |
| Invalid source ID | [`sources/invalid-source-id`](sources/invalid-source-id/case.toml) | n/a |
| No sources | [`sources/no-sources`](sources/no-sources/case.toml) | n/a |
| Selection names an unknown source | [`sources/selection-unknown`](sources/selection-unknown/case.toml) | n/a |
| Selection repeats a source | [`sources/selection-duplicate`](sources/selection-duplicate/case.toml) | n/a |
| Empty selection | [`sources/selection-empty`](sources/selection-empty/case.toml) | n/a |

n/a (CLI): The CLI reports every library error the same way; representative error cases: `knowledge/cli-metadata-missing`, `cli/render/missing-config`.

## Configuration errors

| Feature | Library | CLI |
|---|---|---|
| Malformed TOML | [`config/invalid-toml`](config/invalid-toml/case.toml) | n/a |
| Unknown top-level key | [`config/unknown-top-level-key`](config/unknown-top-level-key/case.toml) | n/a |
| Environment variable unset | [`config/environment-unset`](config/environment-unset/case.toml) | n/a |
| Unclosed environment reference | [`config/environment-unclosed-reference`](config/environment-unclosed-reference/case.toml) | n/a |
| Invalid environment variable name | [`config/environment-invalid-name`](config/environment-invalid-name/case.toml) | n/a |
| Unsupported profile | [`config/profile-unsupported`](config/profile-unsupported/case.toml) | n/a |
| Template directory missing | [`config/templates-dir-missing`](config/templates-dir-missing/case.toml) | n/a |
| Destination escapes the project | [`config/unsafe-destination`](config/unsafe-destination/case.toml) | n/a |

n/a (CLI): The CLI reports every library error the same way; representative error cases: `knowledge/cli-metadata-missing`, `cli/render/missing-config`.

## CLI render

| Feature | Library | CLI |
|---|---|---|
| render (default --config) | n/a | [`cli/render/default-config`](cli/render/default-config/case.toml) |
| --config | n/a | [`cli/render/config-flag`](cli/render/config-flag/case.toml) |
| --source | n/a | [`cli/render/source-override`](cli/render/source-override/case.toml) |
| --source unknown | n/a | [`cli/render/source-override-unknown`](cli/render/source-override-unknown/case.toml) |
| --stdout | n/a | [`cli/render/stdout`](cli/render/stdout/case.toml) |
| --stdout with a directory artifact | n/a | [`cli/render/stdout-directory`](cli/render/stdout-directory/case.toml) |
| --output | n/a | [`cli/render/output`](cli/render/output/case.toml) |
| --stdout with --output | n/a | [`cli/render/stdout-output-conflict`](cli/render/stdout-output-conflict/case.toml) |
| --template-root | n/a | [`cli/render/template-root`](cli/render/template-root/case.toml) |
| One-off --backend sqlite --path | n/a | [`cli/render/one-off-sqlite`](cli/render/one-off-sqlite/case.toml) |
| One-off --backend duckdb --path | n/a | [`cli/render/one-off-duckdb`](cli/render/one-off-duckdb/case.toml) |
| One-off --stdout | n/a | [`cli/render/one-off-stdout`](cli/render/one-off-stdout/case.toml) |
| One-off without --output | n/a | [`cli/render/one-off-requires-output`](cli/render/one-off-requires-output/case.toml) |
| Missing configuration file | n/a | [`cli/render/missing-config`](cli/render/missing-config/case.toml) |

n/a (Library): Command-line flags exist only in the CLI.

## CLI init

| Feature | Library | CLI |
|---|---|---|
| init-templates --dir | n/a | [`cli/render/template-root`](cli/render/template-root/case.toml) |
| init-templates (default) | n/a | [`cli/explain/template-root`](cli/explain/template-root/case.toml) |
| init (detects SQLite) | n/a | [`cli/init/detect-sqlite`](cli/init/detect-sqlite/case.toml) |
| init (no database) | n/a | [`cli/init/empty-project`](cli/init/empty-project/case.toml) |
| init --config | n/a | [`cli/init/config-flag`](cli/init/config-flag/case.toml) |
| init with an existing configuration | n/a | [`cli/init/config-exists`](cli/init/config-exists/case.toml) |
| init ci | n/a | [`cli/init/ci`](cli/init/ci/case.toml) |
| init ci (exists) | n/a | [`cli/init/ci`](cli/init/ci/case.toml) |
| init ci --force | n/a | [`cli/init/ci`](cli/init/ci/case.toml) |
| init ci --path | n/a | [`cli/init/ci`](cli/init/ci/case.toml) |
| init agents (print) | n/a | [`cli/init/agents-print`](cli/init/agents-print/case.toml) |
| init agents --file | n/a | [`cli/init/agents-file`](cli/init/agents-file/case.toml) |
| init agents --file (malformed marker) | n/a | [`cli/init/agents-malformed-marker`](cli/init/agents-malformed-marker/case.toml) |
| init-templates (exists) | n/a | [`cli/init/templates-exists`](cli/init/templates-exists/case.toml) |

n/a (Library): Library init operations: imperative tests in `crates/app/tests/init*.rs`.

## CLI verify

| Feature | Library | CLI |
|---|---|---|
| verify (fresh) | n/a | [`cli/verify/fresh`](cli/verify/fresh/case.toml) |
| verify (drift) | n/a | [`cli/verify/drift`](cli/verify/drift/case.toml) |
| --diff | n/a | [`cli/verify/drift`](cli/verify/drift/case.toml) |
| Directory drift: added, modified, deleted | n/a | [`cli/verify/directory-drift`](cli/verify/directory-drift/case.toml) |
| Missing canonical artifact | n/a | [`cli/verify/missing-artifact`](cli/verify/missing-artifact/case.toml) |
| --config | n/a | [`cli/verify/config-flag`](cli/verify/config-flag/case.toml) |

n/a (Library): Library verify runs inside every library artifact case.

## CLI explain

| Feature | Library | CLI |
|---|---|---|
| explain (default) | n/a | [`cli/explain/default`](cli/explain/default/case.toml) |
| --source | n/a | [`cli/explain/overrides`](cli/explain/overrides/case.toml) |
| --output | n/a | [`cli/explain/overrides`](cli/explain/overrides/case.toml) |
| --stdout | n/a | [`cli/explain/overrides`](cli/explain/overrides/case.toml) |
| --template-root | n/a | [`cli/explain/template-root`](cli/explain/template-root/case.toml) |
| OKF format and knowledge inputs | n/a | [`cli/explain/okf-knowledge`](cli/explain/okf-knowledge/case.toml) |
| Invalid configuration | n/a | [`cli/explain/invalid-config`](cli/explain/invalid-config/case.toml) |
| --stdout with a directory artifact | n/a | [`cli/explain/stdout-directory`](cli/explain/stdout-directory/case.toml) |

n/a (Library): Library explain: imperative tests in `crates/app/tests/explain.rs`.

## CLI doctor

| Feature | Library | CLI |
|---|---|---|
| doctor (default) | n/a | [`cli/doctor/default`](cli/doctor/default/case.toml) |
| --connect | n/a | [`cli/doctor/connect`](cli/doctor/connect/case.toml) |
| --all-sources | n/a | [`cli/doctor/all-sources`](cli/doctor/all-sources/case.toml) |
| Unreachable source | n/a | [`cli/doctor/missing-database`](cli/doctor/missing-database/case.toml) |
| Missing environment | n/a | [`cli/doctor/missing-environment`](cli/doctor/missing-environment/case.toml) |
| Invalid OKF knowledge | n/a | [`cli/doctor/invalid-knowledge`](cli/doctor/invalid-knowledge/case.toml) |
| Missing configuration file | n/a | [`cli/doctor/missing-config`](cli/doctor/missing-config/case.toml) |

n/a (Library): Library doctor: imperative tests in `crates/app/tests/doctor.rs`.

## CLI general

| Feature | Library | CLI |
|---|---|---|
| --help | n/a | [`cli/general/help`](cli/general/help/case.toml) |
| --version | n/a | [`cli/general/version`](cli/general/version/case.toml) |
| Unknown command | n/a | [`cli/general/unknown-command`](cli/general/unknown-command/case.toml) |

n/a (Library): Help, version, and usage exist only in the CLI.

## OKF knowledge

| Feature | Library | CLI |
|---|---|---|
| Configuration in a subdirectory, several sources | [`knowledge/nested-multi-source`](knowledge/nested-multi-source/case.toml) | [`knowledge/cli-nested-multi-source`](knowledge/cli-nested-multi-source/case.toml) |
| Not configured (empty default) | [`knowledge/not-configured`](knowledge/not-configured/case.toml) | [`formats/cli-every-format`](formats/cli-every-format/case.toml) |
| Metadata overlays, concepts, text and binary assets | [`knowledge/authored-metadata-concepts-assets`](knowledge/authored-metadata-concepts-assets/case.toml) | [`knowledge/cli-authored-knowledge`](knowledge/cli-authored-knowledge/case.toml) |

## OKF knowledge errors

| Feature | Library | CLI |
|---|---|---|
| Configured metadata missing | [`knowledge/metadata-missing`](knowledge/metadata-missing/case.toml) | [`knowledge/cli-metadata-missing`](knowledge/cli-metadata-missing/case.toml) |
| Configured content missing | [`knowledge/content-missing`](knowledge/content-missing/case.toml) | n/a |
| Malformed metadata TOML | [`knowledge/metadata-invalid-toml`](knowledge/metadata-invalid-toml/case.toml) | n/a |
| Metadata path is a directory | [`knowledge/metadata-is-directory`](knowledge/metadata-is-directory/case.toml) | n/a |
| Metadata is not UTF-8 | [`knowledge/metadata-not-utf8`](knowledge/metadata-not-utf8/case.toml) | n/a |
| Content path is a file | [`knowledge/content-is-file`](knowledge/content-is-file/case.toml) | n/a |
| Authored document is not UTF-8 | [`knowledge/document-not-utf8`](knowledge/document-not-utf8/case.toml) | n/a |
| Malformed frontmatter | [`knowledge/document-malformed-frontmatter`](knowledge/document-malformed-frontmatter/case.toml) | n/a |
| Frontmatter without type | [`knowledge/document-missing-type`](knowledge/document-missing-type/case.toml) | n/a |
| Reserved index.md | [`knowledge/document-reserved-index`](knowledge/document-reserved-index/case.toml) | n/a |
| Overlay for a missing concept | [`knowledge/missing-concept-target`](knowledge/missing-concept-target/case.toml) | n/a |
| Stale review hash | [`knowledge/stale-review-hash`](knowledge/stale-review-hash/case.toml) | n/a |

n/a (CLI): The CLI reports every library error the same way; representative error cases: `knowledge/cli-metadata-missing`, `cli/render/missing-config`.

## Outside the case suite

| Area | Behavior | Where it is covered |
|---|---|---|
| Sources | PostgreSQL, ClickHouse, MySQL, MariaDB success | Needs servers: backend compatibility suites in `crates/backends/*/tests` and container examples (`just test-examples <backend>`). |
| CLI explain | Library `explain` | Imperative application tests: `crates/app/tests/explain.rs`. |
| CLI doctor | Library `doctor` | Imperative application tests: `crates/app/tests/doctor.rs`. |
| CLI init | Library `init`, `init_ci`, `init_agents`, `init_templates` | Imperative application tests: `crates/app/tests/init*.rs`. |
| Configuration | Output overrides through the library (`RenderRequest` overrides) | Covered through the CLI flags above; library overrides in `crates/app/tests/render.rs`. |
| OKF knowledge | Overrides, input mutation, symlinks, special files, size limits, secrets never echoed | Not expressible as goldens: `crates/app/tests/knowledge.rs`. |
