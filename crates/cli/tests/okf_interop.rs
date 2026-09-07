//! The compiled CLI produces bundles consumed by the actual pinned OKF parser.

#[path = "support/okf_consumer.rs"]
mod okf_consumer;
#[allow(
    dead_code,
    reason = "the shared CLI harness also supports other E2E targets"
)]
mod support;

use std::collections::BTreeSet;

use okf_consumer::{bundle_documents, OkfConsumer};
use rstest::rstest;
use support::CliProject;

const CONFIG: &str = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
format = { kind = "okf", version = "0.2" }
destination = { directory = "knowledge" }
"#;

#[test]
fn generated_sqlite_bundle_is_accepted_by_the_upstream_okf_consumer() {
    let project = CliProject::new();
    project.sqlite(
        "app.db",
        r#"
CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL) STRICT;
CREATE TABLE orders (
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id),
  total INTEGER NOT NULL
) STRICT;
CREATE INDEX orders_by_user ON orders(user_id);
CREATE VIEW user_orders AS SELECT users.name, orders.total FROM users JOIN orders ON orders.user_id = users.id;
CREATE TRIGGER prevent_negative_total BEFORE INSERT ON orders WHEN NEW.total < 0
BEGIN SELECT RAISE(ABORT, 'negative total'); END;
"#,
    );
    project.write("dbmd.toml", CONFIG);

    let output = project.run(["render"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).expect("CLI errors should be UTF-8")
    );
    let documents = bundle_documents(&project.path().join("knowledge"));
    let consumer = OkfConsumer::start();
    let parsed = consumer.parse(&documents, "2030-01-01T00:00:00+00:00");

    assert_eq!(parsed["index.md"]["frontmatter"]["okf_version"], "0.2");
    assert_eq!(
        parsed.len(),
        documents.len(),
        "the complete bundle reaches the consumer"
    );
    let mut concept_types = BTreeSet::new();
    for (path, result) in &parsed {
        assert!(result["parse_error"].is_null(), "{path}: {result}");
        assert_eq!(
            result["frontmatter"], result["roundtrip_frontmatter"],
            "{path}"
        );
        if path.rsplit('/').next() == Some("index.md") {
            continue;
        }
        assert_eq!(result["body"], result["roundtrip_body"], "{path}");
        assert!(result["validation_error"].is_null(), "{path}: {result}");
        concept_types.insert(
            result["frontmatter"]["type"]
                .as_str()
                .expect("concept type should remain text"),
        );
        assert_eq!(
            result["trust"], "unverified",
            "generation alone is not verification: {path}"
        );
        assert_eq!(
            result["stale"], false,
            "freshness is only claimed explicitly: {path}"
        );
    }
    assert_eq!(
        concept_types,
        BTreeSet::from(["SQLite Table", "SQLite Trigger", "SQLite View"])
    );
    let users = &parsed["app/tables/main.users.md"];
    assert_eq!(users["frontmatter"]["title"], "main.users");
    assert_eq!(
        users["frontmatter"]["generated"]["by"],
        concat!("dbmd/", env!("CARGO_PKG_VERSION"))
    );

    let repeat = project.run(["render"]);
    assert!(repeat.status.success());
    let repeated_documents = bundle_documents(&project.path().join("knowledge"));
    assert_eq!(documents, repeated_documents);
    assert_eq!(
        parsed,
        consumer.parse(&repeated_documents, "2030-01-01T00:00:00+00:00")
    );
    let verify = project.run(["verify"]);
    assert!(verify.status.success());
    assert_eq!(
        documents,
        bundle_documents(&project.path().join("knowledge"))
    );
}

#[test]
fn yaml_sensitive_and_unicode_database_names_keep_their_original_meaning() {
    let project = CliProject::new();
    project.sqlite(
        "app.db",
        r#"
CREATE TABLE "yes" (id INTEGER PRIMARY KEY);
CREATE TABLE "null" (id INTEGER PRIMARY KEY);
CREATE TABLE "2026-06-30T14:00:00Z" (id INTEGER PRIMARY KEY);
CREATE TABLE "users: ""sales"" # €" (id INTEGER PRIMARY KEY);
CREATE TABLE "顧客" (id INTEGER PRIMARY KEY);
"#,
    );
    project.write("dbmd.toml", CONFIG);

    let output = project.run(["render"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).expect("CLI errors should be UTF-8")
    );
    let documents = bundle_documents(&project.path().join("knowledge"));
    let parsed = OkfConsumer::start().parse(&documents, "2030-01-01T00:00:00+00:00");

    for (path, result) in &parsed {
        assert!(result["parse_error"].is_null(), "{path}: {result}");
    }
    let titles = parsed
        .values()
        .filter(|result| result["frontmatter"]["type"] == "SQLite Table")
        .map(|result| {
            assert!(result["validation_error"].is_null());
            assert_eq!(result["frontmatter"], result["roundtrip_frontmatter"]);
            result["frontmatter"]["title"]
                .as_str()
                .expect("title should retain YAML string type")
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(
        titles,
        BTreeSet::from([
            "main.yes",
            "main.null",
            "main.2026-06-30T14:00:00Z",
            "main.users: \"sales\" # €",
            "main.顧客",
        ])
    );
    assert_eq!(
        documents,
        bundle_documents(&project.path().join("knowledge"))
    );
}

#[test]
fn multiline_delimiter_identifier_is_consumed_with_an_explicit_upstream_roundtrip_limitation() {
    let project = CliProject::new();
    project.sqlite(
        "app.db",
        "CREATE TABLE \"line\n---\nwith separator\" (id INTEGER PRIMARY KEY);",
    );
    project.write("dbmd.toml", CONFIG);
    let output = project.run(["render"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).expect("CLI errors should be UTF-8")
    );
    let documents = bundle_documents(&project.path().join("knowledge"));

    let parsed = OkfConsumer::start().parse(&documents, "2030-01-01T00:00:00+00:00");

    let concept = &parsed["app/tables/main.line%0A---%0Awith%20separator.md"];
    assert!(concept["parse_error"].is_null());
    assert!(concept["validation_error"].is_null());
    assert_eq!(
        concept["frontmatter"]["title"],
        "main.line\n---\nwith separator"
    );
    // This pinned upstream serializer emits a multiline YAML scalar whose
    // interior delimiter its own parser mistakes for the frontmatter ending.
    assert!(concept["roundtrip_error"]
        .as_str()
        .expect("upstream roundtrip limitation should be explicit")
        .contains("Invalid YAML in frontmatter"));
    assert_eq!(
        documents,
        bundle_documents(&project.path().join("knowledge"))
    );
}

#[test]
fn unicode_line_separator_identifiers_keep_their_exact_codepoints_in_the_consumer() {
    let project = CliProject::new();
    project.sqlite(
        "app.db",
        "CREATE TABLE \"break\u{0085}\u{2028}\u{2029}name\" (id INTEGER PRIMARY KEY);",
    );
    project.write("dbmd.toml", CONFIG);
    let output = project.run(["render"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).expect("CLI errors should be UTF-8")
    );
    let documents = bundle_documents(&project.path().join("knowledge"));

    let parsed = OkfConsumer::start().parse(&documents, "2030-01-01T00:00:00+00:00");

    for (path, result) in &parsed {
        assert!(result["parse_error"].is_null(), "{path}: {result}");
    }
    let concept = parsed
        .values()
        .find(|result| result["frontmatter"]["type"] == "SQLite Table")
        .expect("table should reach the consumer");
    assert!(concept["validation_error"].is_null());
    assert_eq!(
        concept["frontmatter"]["title"],
        "main.break\u{0085}\u{2028}\u{2029}name"
    );
}

#[test]
fn authored_verification_and_freshness_are_understood_by_the_upstream_consumer() {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write(
        "dbmd.toml",
        r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
format = { kind = "okf", version = "0.2", metadata = "knowledge.toml", content = "authored" }
destination = { directory = "knowledge" }
"#,
    );
    project.write(
        "knowledge.toml",
        r#"
[concepts."app/tables/main.users"]
title = "yes"
tags = ["no", "on", "2026-06-30T14:00:00Z"]
custom = { boolean_like = "off", explicit_bool = true, integer = 42 }
"#,
    );
    project.write(
        "authored/metrics/machine.md",
        r#"---
type: Metric
title: "Machine-reviewed usage"
description: "One row per current user."
resource: "https://example.invalid/metrics/usage"
tags: ["usage", "yes"]
sources:
  - id: policy
    resource: "https://example.invalid/policies/usage"
    author: "human:alice"
    usage_count: 42
    last_modified: "2029-01-01T00:00:00Z"
generated: { by: "process:catalog-review", at: "2029-12-01T00:00:00Z" }
verified: { by: "process:catalog-review", at: "2029-12-02T00:00:00Z" }
status: stable
stale_after: "2030-01-01T00:00:00Z"
custom: { label: "no", enabled: true }
---

# Usage

Every current user contributes one unit.[^policy]
"#,
    );
    project.write(
        "authored/metrics/human.md",
        r#"---
type: Metric
title: "Human-reviewed usage"
verified:
  - { by: "process:catalog-review", at: "2029-12-02T00:00:00Z" }
  - { by: "human:alice", at: "2029-12-03T00:00:00Z" }
status: stable
stale_after: "2030-01-01T00:00:00Z"
---

# Reviewed usage

See [usage](machine.md).
"#,
    );

    let output = project.run(["render"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).expect("CLI errors should be UTF-8")
    );
    let documents = bundle_documents(&project.path().join("knowledge"));
    let consumer = OkfConsumer::start();
    let before = consumer.parse(&documents, "2029-12-31T23:59:59+00:00");
    let boundary = consumer.parse(&documents, "2030-01-01T00:00:00+00:00");
    let after = consumer.parse(&documents, "2030-01-01T01:00:01+01:00");

    let generated = &before["app/tables/main.users.md"]["frontmatter"];
    assert_eq!(generated["title"], "yes");
    assert_eq!(
        generated["tags"],
        serde_json::json!(["no", "on", "2026-06-30T14:00:00Z"])
    );
    assert_eq!(
        generated["custom"],
        serde_json::json!({"boolean_like": "off", "explicit_bool": true, "integer": 42})
    );
    assert_eq!(before["app/tables/main.users.md"]["trust"], "unverified");

    let machine = &before["metrics/machine.md"];
    assert!(machine["validation_error"].is_null());
    assert_eq!(machine["trust"], "machine-confirmed");
    assert!(
        machine["frontmatter"]["verified"].is_object(),
        "authored bare mapping should be preserved"
    );
    assert_eq!(
        machine["verified"],
        serde_json::json!([{"by": "process:catalog-review", "at": "2029-12-02T00:00:00Z"}])
    );
    assert_eq!(machine["frontmatter"]["sources"][0]["usage_count"], 42);
    assert_eq!(
        machine["frontmatter"]["sources"][0]["last_modified"],
        "2029-01-01T00:00:00Z"
    );
    assert_eq!(
        machine["frontmatter"]["custom"],
        serde_json::json!({"label": "no", "enabled": true})
    );
    assert_eq!(machine["frontmatter"], machine["roundtrip_frontmatter"]);

    let human = &before["metrics/human.md"];
    assert!(human["validation_error"].is_null());
    assert_eq!(human["trust"], "human-reviewed");
    assert_eq!(
        human["verified"],
        serde_json::json!([
            {"by": "process:catalog-review", "at": "2029-12-02T00:00:00Z"},
            {"by": "human:alice", "at": "2029-12-03T00:00:00Z"},
        ])
    );
    assert_eq!(human["frontmatter"], human["roundtrip_frontmatter"]);

    assert_eq!(before["metrics/machine.md"]["stale"], false);
    assert_eq!(boundary["metrics/machine.md"]["stale"], true);
    assert_eq!(after["metrics/machine.md"]["stale"], true);
    assert_eq!(before["metrics/human.md"]["stale"], false);
    assert_eq!(boundary["metrics/human.md"]["stale"], true);
    assert_eq!(after["metrics/human.md"]["stale"], true);
    assert_eq!(
        documents,
        bundle_documents(&project.path().join("knowledge"))
    );
    assert!(project.run(["verify"]).status.success());
}

#[test]
fn generated_review_binding_is_consumed_and_schema_changes_preserve_the_last_reviewed_bundle() {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write(
        "dbmd.toml",
        r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
format = { kind = "okf", version = "0.2", metadata = "knowledge.toml" }
destination = { directory = "knowledge" }
"#,
    );
    project.write("knowledge.toml", "");
    let initial_render = project.run(["render"]);
    assert!(
        initial_render.status.success(),
        "{}",
        String::from_utf8(initial_render.stderr).expect("CLI errors should be UTF-8")
    );
    let consumer = OkfConsumer::start();
    let initial_documents = bundle_documents(&project.path().join("knowledge"));
    let initial_parsed = consumer.parse(&initial_documents, "2030-01-01T00:00:00+00:00");
    let initial_concept = &initial_parsed["app/tables/main.users.md"];
    assert_eq!(initial_concept["trust"], "unverified");
    let digest = initial_concept["frontmatter"]["dbmd_content_sha256"]
        .as_str()
        .expect("consumer should expose the reviewable content digest");
    project.write(
        "knowledge.toml",
        format!(
            r#"
[concepts."app/tables/main.users"]
content_sha256 = "{digest}"
verified = {{ by = "human:alice", at = "2030-01-01T00:00:00Z" }}
"#
        ),
    );

    let reviewed_render = project.run(["render"]);
    assert!(
        reviewed_render.status.success(),
        "{}",
        String::from_utf8(reviewed_render.stderr).expect("CLI errors should be UTF-8")
    );
    let reviewed_documents = bundle_documents(&project.path().join("knowledge"));
    let reviewed_parsed = consumer.parse(&reviewed_documents, "2030-01-01T00:00:00+00:00");
    let reviewed_concept = &reviewed_parsed["app/tables/main.users.md"];
    assert!(reviewed_concept["validation_error"].is_null());
    assert_eq!(reviewed_concept["trust"], "human-reviewed");
    assert_eq!(
        reviewed_concept["frontmatter"]["dbmd_content_sha256"],
        digest
    );
    assert_eq!(
        reviewed_concept["verified"],
        serde_json::json!([{"by": "human:alice", "at": "2030-01-01T00:00:00Z"}])
    );
    assert!(project.run(["verify"]).status.success());

    project.sqlite("app.db", "ALTER TABLE users ADD COLUMN email TEXT;");
    let changed_render = project.run(["render"]);
    assert_eq!(changed_render.status.code(), Some(1));
    assert!(changed_render.stdout.is_empty());
    assert!(String::from_utf8(changed_render.stderr)
        .expect("binding failure should be UTF-8")
        .contains("content_sha256 no longer matches"));
    assert_eq!(
        reviewed_documents,
        bundle_documents(&project.path().join("knowledge"))
    );

    let changed_verify = project.run(["verify"]);
    assert_eq!(changed_verify.status.code(), Some(1));
    assert!(changed_verify.stdout.is_empty());
    assert!(String::from_utf8(changed_verify.stderr)
        .expect("binding failure should be UTF-8")
        .contains("content_sha256 no longer matches"));
    assert_eq!(
        reviewed_documents,
        bundle_documents(&project.path().join("knowledge"))
    );
}

#[test]
fn authored_computation_contract_reaches_the_consumer_with_typed_parameters_and_assets() {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write(
        "dbmd.toml",
        r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
format = { kind = "okf", version = "0.2", content = "authored" }
destination = { directory = "knowledge" }
"#,
    );
    project.write(
        "authored/references/users.sql",
        "SELECT count(*) FROM users WHERE id >= :minimum_id;\n",
    );
    project.write(
        "authored/computations/user-count.md",
        r#"---
type: Attested Computation
title: User count
runtime: sqlite
parameters:
  - { name: minimum_id, type: integer, required: true }
computation: ../references/users.sql
executor:
  resource: https://example.invalid/executors/sqlite
  receipt: [database, query, parameters, result]
attester:
  resource: https://example.invalid/attesters/sql-equality
status: draft
---

# Computation

Count matching users using the committed [query](../references/users.sql).
"#,
    );

    let output = project.run(["render"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).expect("CLI errors should be UTF-8")
    );
    let documents = bundle_documents(&project.path().join("knowledge"));
    let parsed = OkfConsumer::start().parse(&documents, "2030-01-01T00:00:00+00:00");

    let computation = &parsed["computations/user-count.md"];
    assert!(computation["validation_error"].is_null());
    assert_eq!(computation["frontmatter"]["type"], "Attested Computation");
    assert_eq!(computation["frontmatter"]["runtime"], "sqlite");
    assert_eq!(
        computation["frontmatter"]["parameters"],
        serde_json::json!([{"name": "minimum_id", "type": "integer", "required": true}])
    );
    assert_eq!(
        computation["frontmatter"]["computation"],
        "../references/users.sql"
    );
    assert_eq!(
        computation["frontmatter"]["executor"]["receipt"],
        serde_json::json!(["database", "query", "parameters", "result"])
    );
    assert_eq!(
        computation["frontmatter"]["attester"]["resource"],
        "https://example.invalid/attesters/sql-equality"
    );
    assert_eq!(
        computation["frontmatter"],
        computation["roundtrip_frontmatter"]
    );
    assert_eq!(
        std::fs::read(project.path().join("knowledge/references/users.sql"))
            .expect("computation asset should be copied"),
        b"SELECT count(*) FROM users WHERE id >= :minimum_id;\n"
    );
    assert!(project.run(["verify"]).status.success());
}

#[rstest]
#[case::invalid_yaml(
    "---\ntype: [unterminated\n---\n\n# Users\n",
    "parse_error",
    "Invalid YAML in frontmatter"
)]
#[case::missing_type(
    "---\ntitle: Users\n---\n\n# Users\n",
    "validation_error",
    "Missing required frontmatter keys: type"
)]
fn upstream_consumer_rejects_corrupted_output_without_mutating_the_bundle(
    #[case] malformed: &str,
    #[case] error_kind: &str,
    #[case] expected: &str,
) {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write("dbmd.toml", CONFIG);
    assert!(project.run(["render"]).status.success());
    let documents = bundle_documents(&project.path().join("knowledge"));
    let mut corrupted = documents.clone();
    corrupted.insert("app/tables/main.users.md".to_owned(), malformed.to_owned());

    let result = OkfConsumer::start().parse(&corrupted, "2030-01-01T00:00:00+00:00");

    assert!(result["app/tables/main.users.md"][error_kind]
        .as_str()
        .expect("upstream should reject malformed concept")
        .contains(expected));
    assert_eq!(
        documents,
        bundle_documents(&project.path().join("knowledge"))
    );
    assert!(project.run(["verify"]).status.success());
}
