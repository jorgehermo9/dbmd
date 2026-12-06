#[path = "support/sqlite.rs"]
mod support;

use std::str::FromStr;

use dbmd_backend_sqlite::{introspect, render_source, template_files, SqliteSource};
use dbmd_core::SourceId;
use dbmd_render::{
    OkfKnowledge, OkfVersion, RenderContext, RenderFormat, RenderedArtifact, Renderer,
};
use support::TestDatabase;

#[test]
fn maps_the_sqlite_catalog_and_templates_into_a_renderable_source() {
    let database = TestDatabase::from_sql(include_str!("fixtures/schema_objects/schema.sql"));
    let source = SqliteSource::new(
        SourceId::from_str("app").expect("test source ID should be valid"),
        database.path(),
    );
    let snapshot = introspect(&source).expect("SQLite source should introspect");
    let source = render_source(
        snapshot.id(),
        snapshot.display_name(),
        snapshot.catalog(),
        false,
    );
    let context = RenderContext::new(vec![source]);

    let source = &context.sources()[0];
    assert_eq!(source.backend(), "sqlite");
    assert_eq!(
        source.single_file_template(),
        "backends/sqlite/single_file/source.md.j2"
    );
    assert_eq!(source.objects().len(), 11);
    assert_eq!(
        source
            .objects()
            .iter()
            .map(|object| (object.relative_path(), object.template()))
            .collect::<Vec<_>>(),
        [
            ("tables/main.document_search.md", "table.md.j2"),
            ("tables/main.document_search_config.md", "table.md.j2"),
            ("tables/main.document_search_data.md", "table.md.j2"),
            ("tables/main.document_search_docsize.md", "table.md.j2"),
            ("tables/main.document_search_idx.md", "table.md.j2"),
            ("tables/main.documents.md", "table.md.j2"),
            ("views/main.document_summaries.md", "view.md.j2"),
            ("views/main.document_titles.md", "view.md.j2"),
            (
                "triggers/main.document_summaries%2Edocument_summaries_insert.md",
                "trigger.md.j2"
            ),
            (
                "triggers/main.documents%2Edocuments_prevent_root_delete.md",
                "trigger.md.j2"
            ),
            (
                "triggers/main.documents%2Edocuments_touch_updated_at.md",
                "trigger.md.j2"
            ),
        ]
    );
    insta::assert_yaml_snapshot!("sqlite_render_context", context);
    insta::assert_yaml_snapshot!("sqlite_semantic_manifest", semantic_manifest(&context));

    let renderer = Renderer::embedded(template_files()).expect("SQLite templates should compile");
    let artifact = renderer
        .render(&context)
        .expect("backend-prepared source should render");
    let RenderedArtifact::File(markdown) = artifact else {
        panic!("default rendering should produce a single file");
    };
    let markdown = markdown.into_text().expect("Markdown should be UTF-8");

    assert!(markdown.contains("### `main.documents`"));
    assert!(markdown.contains("### `main.documents.documents_touch_updated_at`"));
    assert!(markdown.contains("**AFTER UPDATE OF title, body**"));
    let repeated = renderer
        .render(&context)
        .expect("repeat SQLite presentation should render");
    assert_eq!(repeated.as_file_bytes(), Some(markdown.as_bytes()));

    let okf_context = RenderContext::new(vec![render_source(
        snapshot.id(),
        snapshot.display_name(),
        snapshot.catalog(),
        true,
    )]);
    let RenderedArtifact::Directory(okf) = renderer
        .render_with_format(
            &okf_context,
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect("SQLite catalog should compose into OKF")
    else {
        panic!("OKF should produce a directory bundle");
    };
    assert_eq!(
        okf.keys()
            .filter(|path| path.as_str().rsplit('/').next() != Some("index.md"))
            .count(),
        okf_context.sources()[0].objects().len(),
    );
}

#[test]
fn knowledge_preserves_raw_quoted_identifiers_and_links_foreign_keys_without_sql_guesses() {
    let database = TestDatabase::from_sql(
        r#"
        CREATE TABLE "user.name" (id INTEGER PRIMARY KEY);
        CREATE TABLE "订单|`[raw]" (user_id INTEGER REFERENCES "user.name"(id));
        CREATE VIEW unrelated AS SELECT * FROM "订单|`[raw]";
    "#,
    );
    let source = SqliteSource::new(SourceId::from_str("app").unwrap(), database.path());
    let snapshot = introspect(&source).unwrap();
    let rendered = render_source(
        snapshot.id(),
        snapshot.display_name(),
        snapshot.catalog(),
        true,
    );
    let table = rendered
        .objects()
        .iter()
        .find(|object| object.metadata().unwrap().title == "main.订单|`[raw]")
        .unwrap();
    assert_eq!(table.metadata().unwrap().description, None);
    assert_eq!(table.relationships().len(), 1);
    assert_eq!(table.relationships()[0].relation, "References");
    assert_eq!(
        table.relationships()[0].target,
        "tables/main.user%2Ename.md"
    );
    let view = rendered
        .objects()
        .iter()
        .find(|object| object.relative_path() == "views/main.unrelated.md")
        .unwrap();
    assert!(
        view.relationships().is_empty(),
        "SQLite has no observed durable view dependency catalog"
    );
    let repeated = render_source(
        snapshot.id(),
        snapshot.display_name(),
        snapshot.catalog(),
        true,
    );
    assert_eq!(rendered, repeated);
}

fn semantic_manifest(context: &RenderContext) -> Vec<serde_json::Value> {
    context.sources().iter().flat_map(|source| source.objects()).map(|object| {
        let metadata = object.metadata().expect("every backend object must supply raw knowledge metadata");
        assert!(!metadata.title.is_empty(), "object titles must not be empty");
        serde_json::json!({
            "path": object.relative_path(),
            "type": object.concept_type(),
            "title": metadata.title,
            "description": metadata.description,
            "relationships": object.relationships().iter().map(|relationship| serde_json::json!({
                "relation": relationship.relation,
                "target": relationship.target,
            })).collect::<Vec<_>>(),
        })
    }).collect()
}
