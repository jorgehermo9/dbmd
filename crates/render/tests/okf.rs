//! The complete OKF artifact contract, independent of databases and CLI processes.

use std::collections::BTreeMap;

use dbmd_test_support::tree::ArtifactTree;

use dbmd_render::{
    ArtifactContent, ConceptType, ObjectMetadata, ObjectRelationship, OkfKnowledge, OkfMetadata,
    OkfVersion, RenderContext, RenderFormat, RenderObject, RenderSource, RenderedArtifact,
    Renderer, TemplateFile,
};

const TEMPLATES: &[TemplateFile] = &[
    TemplateFile::new(
        "object",
        "object",
        "# {{ object.name }}\n\n{{ object.body }}\n",
    ),
    TemplateFile::new("source", "source", "# Test source\n"),
];

fn context() -> RenderContext {
    RenderContext::new(vec![RenderSource::builder(
        "app",
        "sqlite",
        ("source", "source"),
        (),
    )
    .nested(true)
    .objects(vec![
        RenderObject::new(
            "tables/main.orders.md",
            ConceptType::new("SQLite Table"),
            "object",
            serde_json::json!({"name": "orders", "body": "Columns and constraints."}),
        )
        .with_metadata(ObjectMetadata::new(
            "main.orders",
            Some("One row per order.".into()),
        ))
        .with_relationships(vec![ObjectRelationship::new(
            "References",
            "tables/main.users.md",
        )]),
        RenderObject::new(
            "tables/main.users.md",
            ConceptType::new("SQLite Table"),
            "object",
            serde_json::json!({"name": "users", "body": "User identities."}),
        )
        .with_metadata(ObjectMetadata::new("main.users", None)),
    ])
    .build()])
}

fn render(knowledge: &OkfKnowledge) -> BTreeMap<String, ArtifactContent> {
    let RenderedArtifact::Directory(files) = Renderer::embedded(TEMPLATES)
        .unwrap()
        .render_with_format(
            &context(),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge,
            },
        )
        .unwrap()
    else {
        panic!("OKF is a directory");
    };
    files
        .into_iter()
        .map(|(path, content)| (path.as_str().to_owned(), content))
        .collect()
}

#[test]
fn complete_catalog_bundle_has_metadata_provenance_links_and_progressive_indexes() {
    let first = render(&OkfKnowledge::default());
    assert_eq!(first, render(&OkfKnowledge::default()));
    let orders = first["app/tables/main.orders.md"].as_text().unwrap();
    assert!(orders.contains("title: \"main.orders\""));
    assert!(orders.contains("description: \"One row per order.\""));
    assert!(orders.contains("dbmd/0.1.0"));
    assert!(orders.contains("References: [main.users](main.users.md)"));
    assert!(!orders.contains("verified:"));
    assert!(!orders.contains("generated.at"));
    assert!(first["app/tables/index.md"]
        .as_text()
        .unwrap()
        .contains("One row per order."));
    let mut tree = ArtifactTree::default();
    for (path, content) in first {
        tree.insert(path, content.into_bytes());
    }
    insta::assert_snapshot!("complete_knowledge_bundle", tree.to_snapshot());
}

fn knowledge(
    metadata: &str,
    documents: &[(&str, &str)],
) -> Result<OkfKnowledge, dbmd_render::OkfError> {
    let metadata = serde_yaml_ng::from_str(metadata).unwrap();
    OkfKnowledge::new(
        metadata,
        documents
            .iter()
            .map(|(path, text)| (path.parse().unwrap(), ArtifactContent::Text((*text).into())))
            .collect(),
    )
}

fn frontmatter(text: &str) -> serde_yaml_ng::Value {
    serde_yaml_ng::from_str(
        text.strip_prefix("---\n")
            .unwrap()
            .split_once("\n---\n")
            .unwrap()
            .0,
    )
    .unwrap()
}

#[test]
fn overlays_have_deterministic_precedence_and_preserve_typed_provenance_and_extensions() {
    let input = knowledge(
        r#"
defaults:
  title: Default
  tags: [shared]
  status: draft
sources:
  app:
    title: Source
    tags: [shared, app]
concepts:
  app/tables/main.orders:
    title: "Order: [yes] café"
    description: Reviewed order definition
    resource: https://example.test/orders
    tags: [orders]
    status: stable
    stale_after: '2030-01-01T00:00:00+02:00'
    usage_window: {from: '2026-01-01T00:00:00Z', to: '2026-02-01T00:00:00Z'}
    sources:
      - resource: https://example.test/policy
        id: policy
        title: Policy
        author: team:finance
        usage_count: 42
        last_modified: '2026-01-15T00:00:00Z'
    custom: {switch: 'off', enabled: true, count: 3, values: ['yes', '2026-01-01']}
"#,
        &[],
    )
    .unwrap();
    let files = render(&input);
    let order = frontmatter(files["app/tables/main.orders.md"].as_text().unwrap());
    assert_eq!(order["title"], "Order: [yes] café");
    assert_eq!(
        order["tags"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>(),
        ["shared", "app", "orders"]
    );
    assert_eq!(order["sources"][1]["usage_count"], 42);
    assert_eq!(order["custom"]["switch"], "off");
    assert_eq!(order["custom"]["enabled"], true);
    assert_eq!(order["status"], "stable");
    assert_eq!(
        frontmatter(files["app/tables/main.users.md"].as_text().unwrap())["title"],
        "Source"
    );
    assert_eq!(files, render(&input));
}

#[rstest::rstest]
#[case::unknown_source("sources: {missing: {title: Missing}}", "not selected")]
#[case::unknown_concept("concepts: {app/tables/typo: {title: Missing}}", "does not exist")]
fn unknown_overlay_targets_fail_instead_of_silently_disappearing(
    #[case] metadata: &str,
    #[case] message: &str,
) {
    let input = knowledge(metadata, &[]).unwrap();
    let error = Renderer::embedded(TEMPLATES)
        .unwrap()
        .render_with_format(
            &context(),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &input,
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains(message), "{error}");
}

#[rstest::rstest]
#[case::naive_timestamp("stale_after: '2026-01-01T00:00:00'", "offset")]
#[case::invalid_timestamp("stale_after: 'not-a-time'", "offset")]
#[case::reversed_window(
    "usage_window: {from: '2026-02-01T00:00:00Z', to: '2026-01-01T00:00:00Z'}",
    "must not be after"
)]
#[case::duplicate_source_id("sources: [{resource: a, id: a}, {resource: b, id: a}]", "unique")]
#[case::empty_resource("sources: [{resource: ''}]", "must not be empty")]
#[case::bad_actor("generated: {by: somebody}", "actor")]
#[case::reserved_field("dbmd_content_sha256: value", "format-owned")]
#[case::nan("custom: .nan", "finite")]
#[case::infinity("custom: {nested: [.inf]}", "finite")]
#[case::negative_infinity("custom: -.inf", "finite")]
#[case::nonstring_key("custom: {42: value}", "keys must be strings")]
#[case::tagged_value("custom: !unregistered tagged", "tags")]
fn invalid_optional_metadata_is_rejected_with_field_diagnostics(
    #[case] fields: &str,
    #[case] expected: &str,
) {
    let document = format!("---\ntype: Metric\n{fields}\n---\n\n# Definition\n");
    let error = knowledge("{}", &[("metrics/revenue.md", &document)]).unwrap_err();
    assert!(error.to_string().contains(expected), "{error}");
    assert!(!error.to_string().contains("not-a-time"));
}

#[rstest::rstest]
#[case("draft")]
#[case("stable")]
#[case("deprecated")]
fn authored_lifecycle_values_and_unknown_types_are_preserved(#[case] status: &str) {
    let document = format!("---\ntype: Team Specialized Concept\nstatus: {status}\ncustom: {{answer: 42}}\n---\n\nA definition.\n");
    let files = render(&knowledge("{}", &[("policies/customer.md", &document)]).unwrap());
    assert_eq!(files["policies/customer.md"].as_text().unwrap(), document);
}

#[rstest::rstest]
#[case("status: unsupported")]
#[case("type: 42")]
#[case("verified: [{by: 'human:a'}]")]
#[case("sources: [{title: missing_resource}]")]
fn malformed_typed_frontmatter_is_rejected(#[case] field: &str) {
    let document = format!("---\ntype: Metric\n{field}\n---\n\nBody\n");
    assert!(knowledge("{}", &[("metrics/invalid.md", &document)]).is_err());
}

#[rstest::rstest]
#[case::bare("{by: 'human:finance', at: '2026-01-01T12:00:00Z'}")]
#[case::list("[{by: 'process:checks', at: '2026-01-01T12:00:00Z'}, {by: 'human:finance', at: '2026-01-02T12:00:00+02:00'}]")]
fn authored_verification_events_are_preserved_without_invention(#[case] events: &str) {
    let document = format!("---\ntype: Metric\nverified: {events}\n---\n\nRevenue definition\n");
    let files = render(&knowledge("{}", &[("metrics/revenue.md", &document)]).unwrap());
    assert_eq!(files["metrics/revenue.md"].as_text().unwrap(), document);
    assert!(
        frontmatter(files["app/tables/main.orders.md"].as_text().unwrap())
            .get("verified")
            .is_none()
    );
}

#[test]
fn generated_reviews_require_exact_content_binding_and_fail_after_a_semantic_change() {
    let baseline = render(&OkfKnowledge::default());
    let yaml = frontmatter(baseline["app/tables/main.orders.md"].as_text().unwrap());
    let digest = yaml["dbmd_content_sha256"].as_str().unwrap();
    let fields = format!("concepts:\n  app/tables/main.orders:\n    content_sha256: '{digest}'\n    verified: {{by: 'human:finance', at: '2026-01-01T00:00:00Z'}}\n    generated: {{by: 'dbmd/0.1.0', at: '2025-12-31T00:00:00Z'}}\n");
    let approved = knowledge(&fields, &[]).unwrap();
    let files = render(&approved);
    let reviewed = frontmatter(files["app/tables/main.orders.md"].as_text().unwrap());
    assert_eq!(reviewed["verified"][0]["by"], "human:finance");
    assert_eq!(reviewed["dbmd_content_sha256"], digest);
    let changed = knowledge(&format!("{fields}    description: Changed meaning\n"), &[]).unwrap();
    let error = Renderer::embedded(TEMPLATES)
        .unwrap()
        .render_with_format(
            &context(),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &changed,
            },
        )
        .unwrap_err();
    assert!(error.to_string().contains("no longer matches"));
}

#[rstest::rstest]
#[case::defaults("defaults: {verified: {by: 'human:a', at: '2026-01-01T00:00:00Z'}}")]
#[case::source("sources: {app: {generated: {by: 'dbmd/0.1.0', at: '2026-01-01T00:00:00Z'}}}")]
#[case::unbound(
    "concepts: {app/tables/main.orders: {verified: {by: 'human:a', at: '2026-01-01T00:00:00Z'}}}"
)]
#[case::invalid_digest("concepts: {app/tables/main.orders: {content_sha256: bad}}")]
fn unbound_generated_review_claims_are_rejected(#[case] metadata: &str) {
    assert!(knowledge(metadata, &[]).is_err());
}

#[rstest::rstest]
#[case::inline("runtime: sqlite", "# Computation\n\n```sql\nSELECT 1;\n```\n")]
#[case::file(
    "runtime: sqlite\ncomputation: /references/revenue.sql",
    "# Definition\nReview the referenced computation.\n"
)]
fn computation_contracts_and_assets_are_packaged_without_execution(
    #[case] fields: &str,
    #[case] body: &str,
) {
    let document = format!("---\ntype: Attested Computation\n{fields}\nparameters: [{{name: year, type: integer, required: true}}]\nexecutor: {{resource: /references/run.md, receipt: [executed_sql, result]}}\nattester: {{resource: https://example.invalid/attest}}\n---\n\n{body}");
    let sql = "SELECT ':year'; -- bytes preserved\n";
    let input = knowledge(
        "{}",
        &[
            ("computations/revenue.md", &document),
            ("references/revenue.sql", sql),
        ],
    )
    .unwrap();
    let files = render(&input);
    assert_eq!(
        files["computations/revenue.md"].as_text().unwrap(),
        document
    );
    assert_eq!(files["references/revenue.sql"].as_bytes(), sql.as_bytes());
}

#[rstest::rstest]
#[case::missing_runtime("", "# Computation\n\n```sql\nSELECT 1\n```\n")]
#[case::missing_computation("runtime: sqlite", "Definition only")]
#[case::two_definitions(
    "runtime: sqlite\ncomputation: /query.sql",
    "# Computation\n\n```sql\nSELECT 1\n```\n"
)]
#[case::unclosed_fence("runtime: sqlite", "# Computation\n\n```sql\nSELECT 1\n")]
#[case::mismatched_fence("runtime: sqlite", "# Computation\n\n```sql\nSELECT 1\n~~~\n")]
#[case::empty_fence("runtime: sqlite", "# Computation\n\n```sql\n```\n")]
#[case::indented_literal(
    "runtime: sqlite",
    "    # Computation\n\n    ```sql\n    SELECT 1\n    ```\n"
)]
#[case::indented_fence(
    "runtime: sqlite",
    "# Computation\n\n    ```sql\n    SELECT 1\n    ```\n"
)]
#[case::duplicate_parameters("runtime: sqlite\ncomputation: /query.sql\nparameters: [{name: x, type: integer, required: true}, {name: x, type: integer, required: false}]", "Definition")]
#[case::literal_nested_section(
    "runtime: sqlite",
    "~~~~markdown\n# Computation\n```sql\nSELECT 1\n```\n# Example\n~~~~\n"
)]
fn invalid_computations_cannot_be_published(#[case] fields: &str, #[case] body: &str) {
    let document = format!("---\ntype: Attested Computation\n{fields}\n---\n\n{body}\n");
    assert!(knowledge("{}", &[("computations/invalid.md", &document)]).is_err());
}

#[test]
fn authored_logs_and_binary_assets_are_byte_exact_and_indexed() {
    let log =
        "# Updates\n\n## 2026-02-01\n\n- Updated policy.\n\n## 2026-01-01\n\n- Initial catalog.\n";
    let input = OkfKnowledge::new(
        Default::default(),
        BTreeMap::from([
            ("log.md".parse().unwrap(), ArtifactContent::Text(log.into())),
            (
                "references/diagram.png".parse().unwrap(),
                ArtifactContent::Binary(vec![137, 80, 78, 71, 0, 255]),
            ),
        ]),
    )
    .unwrap();
    let files = render(&input);
    assert_eq!(files["log.md"].as_text().unwrap(), log);
    assert_eq!(
        files["references/diagram.png"].as_bytes(),
        &[137, 80, 78, 71, 0, 255]
    );
    assert!(files["references/index.md"]
        .as_text()
        .unwrap()
        .contains("diagram.png"));
}

#[rstest::rstest]
#[case::root_index("index.md", "# manual index")]
#[case::nested_index("metrics/index.md", "# manual index")]
#[case::log_frontmatter("log.md", "---\ntype: Log\n---\n\n## 2026-01-01\n")]
#[case::log_oldest_first("log.md", "## 2026-01-01\n\n## 2026-02-01\n")]
#[case::log_duplicate_date("log.md", "## 2026-01-01\n\n## 2026-01-01\n")]
#[case::log_invalid_date("log.md", "## 2026-02-30\n")]
#[case::missing_frontmatter("metric.md", "# Revenue\n")]
#[case::unterminated_frontmatter("metric.md", "---\ntype: Metric\n")]
fn invalid_authored_documents_are_rejected(#[case] path: &str, #[case] contents: &str) {
    assert!(knowledge("{}", &[(path, contents)]).is_err());
}

#[test]
fn authored_content_cannot_overwrite_a_generated_catalog_concept() {
    let input = knowledge(
        "{}",
        &[(
            "app/tables/main.orders.md",
            "---\ntype: Metric\n---\n\nNot a catalog table\n",
        )],
    )
    .unwrap();
    let error = Renderer::embedded(TEMPLATES)
        .unwrap()
        .render_with_format(
            &context(),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &input,
            },
        )
        .unwrap_err();
    assert!(matches!(
        error,
        dbmd_render::RenderError::DuplicateArtifactPath(_)
    ));
}

#[test]
fn relationship_links_escape_raw_labels_and_retain_literal_encoded_filenames() {
    let title = "main.[**顧客**] <safe>";
    let context = RenderContext::new(vec![RenderSource::builder(
        "app",
        "sqlite",
        ("source", "source"),
        (),
    )
    .nested(true)
    .objects(vec![
        RenderObject::new(
            "tables/orders.md",
            ConceptType::new("SQLite Table"),
            "object",
            serde_json::json!({"name":"orders", "body":"Orders."}),
        )
        .with_relationships(vec![
            ObjectRelationship::new("References", "tables/encoded%2Fname.md"),
            ObjectRelationship::new("References", "tables/encoded%2Fname.md"),
            ObjectRelationship::new("Depends on", "views/missing.md"),
        ]),
        RenderObject::new(
            "tables/encoded%2Fname.md",
            ConceptType::new("SQLite Table"),
            "object",
            serde_json::json!({"name":"special", "body":"Special."}),
        )
        .with_metadata(ObjectMetadata::new(
            title,
            Some("Line one\nline two".into()),
        )),
    ])
    .build()]);
    let RenderedArtifact::Directory(files) = Renderer::embedded(TEMPLATES)
        .unwrap()
        .render_with_format(
            &context,
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .unwrap()
    else {
        panic!("directory");
    };
    let orders = files[&"app/tables/orders.md".parse().unwrap()]
        .as_text()
        .unwrap();
    assert_eq!(orders.matches("References:").count(), 1);
    assert!(
        orders.contains("[main.\\[\\*\\*顧客\\*\\*\\] &lt;safe&gt;](encoded%252Fname.md)"),
        "{orders}"
    );
    assert!(orders.contains("outside this bundle's catalog coverage"));
    assert!(!orders.contains("](../views/missing.md)"));
    assert!(orders.contains("Orders.\n\n## Relationships"));
    let special = frontmatter(
        files[&"app/tables/encoded%2Fname.md".parse().unwrap()]
            .as_text()
            .unwrap(),
    );
    assert_eq!(special["title"], title);
    assert_eq!(special["description"], "Line one line two");
}

#[test]
fn file_directory_collisions_fail_during_in_memory_assembly() {
    let input = knowledge("{}", &[("app/tables", "an asset, not a directory")]).unwrap();
    let error = Renderer::embedded(TEMPLATES)
        .unwrap()
        .render_with_format(
            &context(),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &input,
            },
        )
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("both an asset file and a bundle directory"));
}

#[rstest::rstest]
#[case::numeric("type: 42")]
#[case::boolean("type: true")]
#[case::null("type: null")]
#[case::numeric_title("type: Metric\ntitle: 42")]
#[case::numeric_tag("type: Metric\ntags: [42]")]
#[case::numeric_actor("type: Metric\ngenerated: {by: 42}")]
fn yaml_scalar_coercion_cannot_publish_wrong_field_types(#[case] fields: &str) {
    let document = format!("---\n{fields}\n---\n\nBody\n");
    assert!(knowledge("{}", &[("metric.md", &document)]).is_err());
}

#[rstest::rstest]
#[case::eof("---\ntype: Metric\n---")]
#[case::newline("---\ntype: Metric\n---\n")]
#[case::crlf("---\r\ntype: Metric\r\n---")]
fn type_only_documents_are_valid_and_preserved_byte_exactly(#[case] document: &str) {
    let files = render(&knowledge("{}", &[("metric.md", document)]).unwrap());
    assert_eq!(files["metric.md"].as_text().unwrap(), document);
}

#[test]
fn empty_parameter_override_clears_inherited_parameters_and_nested_extensions_survive() {
    let metadata = r#"
defaults:
  parameters: [{name: year, type: integer, required: true, custom: {hint: 'yes'}}]
  executor: {resource: /executor, custom: {mode: 'off'}}
  attester: {resource: /attester, custom: [1, 2]}
  usage_window: {from: '2026-01-01T00:00:00Z', to: '2026-02-01T00:00:00Z', timezone: 'UTC'}
  generated: {by: 'dbmd/0.1.0', custom: {catalog: true}}
concepts:
  app/tables/main.orders:
    parameters: []
    verified: []
"#;
    let files = render(&knowledge(metadata, &[]).unwrap());
    let orders = frontmatter(files["app/tables/main.orders.md"].as_text().unwrap());
    let users = frontmatter(files["app/tables/main.users.md"].as_text().unwrap());
    assert!(orders["parameters"].as_sequence().unwrap().is_empty());
    assert!(orders["verified"].as_sequence().unwrap().is_empty());
    assert_eq!(users["parameters"][0]["custom"]["hint"], "yes");
    assert_eq!(orders["executor"]["custom"]["mode"], "off");
    assert_eq!(orders["attester"]["custom"][0], 1);
    assert_eq!(orders["usage_window"]["timezone"], "UTC");
    assert_eq!(orders["generated"]["custom"]["catalog"], true);
}

#[test]
fn default_knowledge_is_the_valid_empty_authored_input() {
    let constructed = OkfKnowledge::new(OkfMetadata::default(), BTreeMap::new())
        .expect("empty authored input satisfies every knowledge invariant");

    assert_eq!(
        render(&OkfKnowledge::default()),
        render(&constructed),
        "Default must be indistinguishable from validated empty input"
    );
}

#[test]
fn okf_format_merges_the_knowledge_it_carries() {
    let policy = "---\ntype: Policy\n---\n\nCustomers are accounts with one order.\n";
    let input = knowledge(
        "concepts: {app/tables/main.orders: {title: Reviewed orders}}",
        &[("policies/customer.md", policy)],
    )
    .unwrap();

    let files = render(&input);

    assert_eq!(files["policies/customer.md"].as_text().unwrap(), policy);
    assert_eq!(
        frontmatter(files["app/tables/main.orders.md"].as_text().unwrap())["title"],
        "Reviewed orders"
    );
}
