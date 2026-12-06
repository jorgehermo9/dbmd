use std::fs;

use dbmd_render::{
    embedded_template_files, ArtifactContent, ArtifactPath, ConceptType, OkfKnowledge, OkfVersion,
    RenderContext, RenderError, RenderFormat, RenderObject, RenderSource, RenderedArtifact,
    Renderer, SourceLayout, TemplateFile,
};
use serde::Serialize;
use serde_json::Value;

const TEST_TEMPLATES: &[TemplateFile] = &[
    TemplateFile::new(
        "single_file/backends/test/source.md.j2",
        "backends/test/single_file/source.md.j2",
        "{% if source.nested %}## Source: `{{ source.id }}`\n\n{% endif %}{% for object in source.data.widgets %}{{ source.data.object_heading }} {{ object.qualified_name }}\n\n{{ object.definition }}\n{% endfor %}",
    ),
    TemplateFile::new(
        "directory/backends/test/source.md.j2",
        "backends/test/directory/source.md.j2",
        "# Database: {{ source.name }}\n{% for object in source.data.widgets %}- [{{ object.qualified_name }}](widgets/{{ object.file_name }})\n{% endfor %}",
    ),
    TemplateFile::new(
        "directory/backends/test/widget.md.j2",
        "backends/test/directory/widget.md.j2",
        "{{ heading }} {{ object.qualified_name }}\n\n{{ object.definition }}\n",
    ),
];

#[derive(Clone, Serialize)]
struct TestObject {
    qualified_name: String,
    file_name: String,
    definition: String,
}

#[derive(Serialize)]
struct TestData {
    object_heading: &'static str,
    widgets: Vec<TestObject>,
}

fn source(id: &str, display_name: Option<&str>, object_name: &str, nested: bool) -> RenderSource {
    source_with_concept_type(id, display_name, object_name, nested, "Database Widget")
}

fn source_with_concept_type(
    id: &str,
    display_name: Option<&str>,
    object_name: &str,
    nested: bool,
    concept_type: &'static str,
) -> RenderSource {
    let object = TestObject {
        qualified_name: format!("`main.{object_name}`"),
        file_name: format!("main.{object_name}.md"),
        definition: format!("Definition of {object_name}"),
    };
    let data = TestData {
        object_heading: if nested { "####" } else { "###" },
        widgets: vec![object.clone()],
    };
    RenderSource::builder(
        id,
        "test",
        (
            TEST_TEMPLATES[0].template_name,
            TEST_TEMPLATES[1].template_name,
        ),
        data,
    )
    .display_name(display_name.map(|name| format!("`{name}`")))
    .nested(nested)
    .objects(vec![RenderObject::new(
        format!("widgets/{}", object.file_name),
        ConceptType::new(concept_type),
        TEST_TEMPLATES[2].template_name,
        object,
    )])
    .build()
}

#[test]
fn renders_multiple_backend_prepared_sources_as_one_document() {
    let context = RenderContext::new(vec![
        source("analytics", Some("Analytics"), "events", true),
        source("app", None, "users", true),
    ]);
    let artifact = Renderer::embedded(TEST_TEMPLATES)
        .expect("embedded templates should compile")
        .render(&context)
        .expect("render context should render");
    let RenderedArtifact::File(markdown) = artifact else {
        panic!("default renderer should produce one file");
    };
    let markdown = markdown
        .as_text()
        .expect("native Markdown should remain typed text");
    assert!(markdown.contains("## Source: `analytics`"));
    assert!(markdown.contains("#### `main.events`"));
    assert!(markdown.contains("## Source: `app`"));
}

#[test]
fn renders_backend_declared_directory_objects_without_knowing_their_family() {
    let context = RenderContext::new(vec![
        source("analytics", Some("Analytics"), "events", true),
        source("app", None, "users", true),
    ]);
    let artifact = Renderer::embedded(TEST_TEMPLATES)
        .expect("embedded templates should compile")
        .render_with_format(
            &context,
            RenderFormat::DbmdDirectory {
                source_layout: SourceLayout::Auto,
            },
        )
        .expect("render context should render");
    let RenderedArtifact::Directory(files) = artifact else {
        panic!("directory options should produce a directory artifact");
    };
    assert_eq!(
        files.keys().map(ArtifactPath::as_str).collect::<Vec<_>>(),
        [
            "analytics/index.md",
            "analytics/widgets/main.events.md",
            "app/index.md",
            "app/widgets/main.users.md",
            "index.md",
        ]
    );
    let object_path = "analytics/widgets/main.events.md"
        .parse::<ArtifactPath>()
        .expect("object path should be valid");
    assert_eq!(
        files[&object_path]
            .as_text()
            .expect("native Markdown should remain typed text"),
        "# `main.events`\n\nDefinition of events"
    );
}

#[test]
fn one_source_auto_and_nested_layouts_have_distinct_single_file_and_directory_shapes() {
    let renderer = Renderer::embedded(TEST_TEMPLATES).expect("templates should compile");
    let auto_context = RenderContext::new(vec![source("app", None, "users", false)]);
    let nested_context = RenderContext::new(vec![source("app", None, "users", true)]);

    let RenderedArtifact::File(auto_file) = renderer
        .render(&auto_context)
        .expect("one-source auto file should render")
    else {
        panic!("default options should render one file");
    };
    let RenderedArtifact::File(nested_file) = renderer
        .render_with_format(
            &nested_context,
            RenderFormat::DbmdFile {
                source_layout: SourceLayout::Nested,
            },
        )
        .expect("one-source nested file should render")
    else {
        panic!("nested single-file options should render one file");
    };
    assert!(!auto_file
        .as_text()
        .expect("auto Markdown should be text")
        .contains("Source: `app`"));
    assert!(nested_file
        .as_text()
        .expect("nested Markdown should be text")
        .contains("Source: `app`"));

    let RenderedArtifact::Directory(auto_directory) = renderer
        .render_with_format(
            &auto_context,
            RenderFormat::DbmdDirectory {
                source_layout: SourceLayout::Auto,
            },
        )
        .expect("one-source auto directory should render")
    else {
        panic!("directory options should render a directory");
    };
    let RenderedArtifact::Directory(nested_directory) = renderer
        .render_with_format(
            &nested_context,
            RenderFormat::DbmdDirectory {
                source_layout: SourceLayout::Nested,
            },
        )
        .expect("one-source nested directory should render")
    else {
        panic!("directory options should render a directory");
    };
    assert_eq!(
        auto_directory
            .keys()
            .map(ArtifactPath::as_str)
            .collect::<Vec<_>>(),
        ["index.md", "widgets/main.users.md"]
    );
    assert_eq!(
        nested_directory
            .keys()
            .map(ArtifactPath::as_str)
            .collect::<Vec<_>>(),
        ["app/index.md", "app/widgets/main.users.md", "index.md"]
    );
}

#[test]
fn artifact_paths_reject_absolute_and_parent_traversal() {
    for invalid in [
        "",
        "/index.md",
        "../index.md",
        "tables/../../index.md",
        "./index.md",
        "tables//index.md",
        "tables\\index.md",
        "C:/index.md",
        "C:index.md",
        "tables/index.md\0ignored",
    ] {
        assert!(
            invalid.parse::<ArtifactPath>().is_err(),
            "accepted {invalid}"
        );
    }
}

#[test]
fn directory_manifests_reject_duplicate_and_reserved_paths() {
    let data = TestData {
        object_heading: "###",
        widgets: Vec::new(),
    };
    let object = TestObject {
        qualified_name: "`main.widget`".to_string(),
        file_name: "main.widget.md".to_string(),
        definition: "Definition".to_string(),
    };
    for objects in [
        vec![
            RenderObject::new(
                "widgets/main.widget.md",
                ConceptType::new("Database Widget"),
                TEST_TEMPLATES[2].template_name,
                &object,
            ),
            RenderObject::new(
                "widgets/main.widget.md",
                ConceptType::new("Database Widget"),
                TEST_TEMPLATES[2].template_name,
                &object,
            ),
        ],
        vec![RenderObject::new(
            "index.md",
            ConceptType::new("Database Widget"),
            TEST_TEMPLATES[2].template_name,
            &object,
        )],
    ] {
        let source = RenderSource::builder(
            "app",
            "test",
            (
                TEST_TEMPLATES[0].template_name,
                TEST_TEMPLATES[1].template_name,
            ),
            &data,
        )
        .objects(objects)
        .build();
        let error = Renderer::embedded(TEST_TEMPLATES)
            .expect("embedded templates should compile")
            .render_with_format(
                &RenderContext::new(vec![source]),
                RenderFormat::DbmdDirectory {
                    source_layout: SourceLayout::Auto,
                },
            )
            .expect_err("colliding manifest paths must be rejected");
        assert!(matches!(error, RenderError::DuplicateArtifactPath(_)));
    }
}

#[test]
fn custom_template_root_is_a_complete_independent_profile() {
    let root = tempfile::tempdir().expect("template root should be created");
    for file in embedded_template_files().iter().chain(TEST_TEMPLATES) {
        let path = root.path().join("agent").join(file.relative_path);
        fs::create_dir_all(path.parent().expect("template should have a parent"))
            .expect("template directories should be created");
        let contents = if file.template_name == "database.md.j2" {
            "# Custom database for `{{ context.sources[0].id }}`\n"
        } else {
            file.contents
        };
        fs::write(path, contents).expect("custom template should be written");
    }
    let context = RenderContext::new(vec![source("app", None, "users", false)]);
    let artifact = Renderer::from_template_root(root.path(), "agent", TEST_TEMPLATES)
        .expect("complete custom profile should load")
        .render(&context)
        .expect("custom profile should render");
    let RenderedArtifact::File(markdown) = artifact else {
        panic!("custom single-file profile should produce one file");
    };
    assert_eq!(
        markdown
            .as_text()
            .expect("custom Markdown should remain typed text"),
        "# Custom database for `app`"
    );
}

#[test]
fn custom_template_root_does_not_fall_back_to_embedded_files() {
    let root = tempfile::tempdir().expect("template root should be created");
    let database_template = root.path().join("agent/single_file/database.md.j2");
    fs::create_dir_all(
        database_template
            .parent()
            .expect("template should have a parent"),
    )
    .expect("template directory should be created");
    fs::write(database_template, "# Incomplete\n").expect("template should be written");
    let Err(error) = Renderer::from_template_root(root.path(), "agent", TEST_TEMPLATES) else {
        panic!("missing custom files must not fall back to embedded templates");
    };
    assert!(error.to_string().contains("directory/enum.md.j2"));
}

#[test]
fn render_context_serializes_the_version_two_common_envelope() {
    let context = RenderContext::new(vec![source(
        "analytics",
        Some("Analytics"),
        "events",
        false,
    )]);

    let serialized = serde_json::to_value(&context).expect("render context should serialize");
    let source = &serialized["sources"][0];

    assert_eq!(serialized["version"], Value::from(2));
    assert_eq!(source["id"], "analytics");
    assert_eq!(source["name"], "`Analytics`");
    assert_eq!(source["has_display_name"], true);
    assert_eq!(source["backend"], "test");
    assert_eq!(
        source["single_file_template"],
        "backends/test/single_file/source.md.j2"
    );
    assert_eq!(
        source["directory_template"],
        "backends/test/directory/source.md.j2"
    );
    assert_eq!(source["nested"], false);
    assert!(source.get("data").is_some());
}

#[test]
fn source_layout_requires_backend_context_to_match_the_resolved_cardinality() {
    let renderer = Renderer::embedded(TEST_TEMPLATES).expect("templates should compile");
    let cases = [
        (
            "single auto expects no nesting",
            vec![source("app", None, "users", true)],
            RenderFormat::DbmdFile {
                source_layout: SourceLayout::Auto,
            },
        ),
        (
            "single nested expects nesting",
            vec![source("app", None, "users", false)],
            RenderFormat::DbmdFile {
                source_layout: SourceLayout::Nested,
            },
        ),
        (
            "multiple auto expects nesting",
            vec![
                source("app", None, "users", false),
                source("analytics", None, "events", false),
            ],
            RenderFormat::DbmdFile {
                source_layout: SourceLayout::Auto,
            },
        ),
    ];

    for (case, sources, options) in cases {
        let error = renderer
            .render_with_format(&RenderContext::new(sources), options)
            .expect_err(case);
        assert!(
            matches!(error, RenderError::InconsistentSourceLayout),
            "{case}: {error}"
        );
    }
}

fn okf_bundle() -> std::collections::BTreeMap<ArtifactPath, ArtifactContent> {
    let context = RenderContext::new(vec![source("app", Some("App"), "users", true)]);
    let artifact = Renderer::embedded(TEST_TEMPLATES)
        .expect("embedded templates should compile")
        .render_with_format(
            &context,
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect("OKF bundle should render");
    let RenderedArtifact::Directory(files) = artifact else {
        panic!("OKF should always produce a directory bundle");
    };
    files
}

#[test]
fn okf_v02_complete_bundle_matches_the_reviewed_format_snapshot() {
    let files = okf_bundle();
    let complete_bundle = files
        .iter()
        .map(|(path, content)| {
            (
                path.as_str(),
                content.as_text().expect("OKF files should be UTF-8"),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();

    insta::assert_yaml_snapshot!("okf_v02_complete_bundle", complete_bundle);
}

#[test]
fn okf_v02_file_set_is_always_source_nested() {
    let files = okf_bundle();

    assert_eq!(
        files.keys().map(ArtifactPath::as_str).collect::<Vec<_>>(),
        [
            "app/index.md",
            "app/widgets/index.md",
            "app/widgets/main.users.md",
            "index.md"
        ]
    );
}

#[test]
fn okf_v02_root_index_declares_the_exact_version() {
    let files = okf_bundle();

    assert_eq!(
        files[&"index.md".parse::<ArtifactPath>().expect("valid path")]
            .as_text()
            .expect("OKF index should be text")
            .lines()
            .take(3)
            .collect::<Vec<_>>(),
        ["---", "okf_version: \"0.2\"", "---"]
    );
}

#[test]
fn okf_v02_source_index_is_reserved_and_untyped() {
    let files = okf_bundle();

    assert!(
        !files[&"app/index.md".parse::<ArtifactPath>().expect("valid path")]
            .as_text()
            .expect("source index should be text")
            .starts_with("---")
    );
}

#[test]
fn okf_v02_concepts_have_semantic_type_frontmatter_and_preserve_the_body() {
    let files = okf_bundle();
    let concept = files[&"app/widgets/main.users.md"
        .parse::<ArtifactPath>()
        .expect("valid path")]
        .as_text()
        .expect("OKF concept should be text");

    assert!(concept.starts_with("---\ntype: \"Database Widget\"\n"));
    assert!(concept.ends_with("# `main.users`\n\nDefinition of users\n"));
}

#[test]
fn okf_v02_conformance_is_pinned_to_the_reviewed_upstream_revision() {
    assert_eq!(
        OkfVersion::V0_2.specification_revision(),
        "62432a095456147ee71e70ac6e4dc0d2dea3ac30"
    );
    assert!(
        include_str!("../../../docs/product/features/artifact-formats.md")
            .contains(OkfVersion::V0_2.specification_revision())
    );
}

#[test]
fn okf_source_paths_remain_stable_when_a_second_source_is_added() {
    let renderer = Renderer::embedded(TEST_TEMPLATES).expect("templates should compile");
    let app = source("app", Some("App"), "users", true);
    let first = renderer
        .render_with_format(
            &RenderContext::new(vec![app.clone()]),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect("one-source OKF bundle should render");
    let second = renderer
        .render_with_format(
            &RenderContext::new(vec![
                source("warehouse", Some("Warehouse"), "events", true),
                app,
            ]),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect("multi-source OKF bundle should render");
    let RenderedArtifact::Directory(first) = first else {
        panic!("OKF should render a directory")
    };
    let RenderedArtifact::Directory(second) = second else {
        panic!("OKF should render a directory")
    };
    let app_path = "app/widgets/main.users.md"
        .parse::<ArtifactPath>()
        .expect("valid path");

    assert_eq!(first[&app_path], second[&app_path]);
}

#[test]
fn okf_root_links_preserve_render_context_order() {
    let renderer = Renderer::embedded(TEST_TEMPLATES).expect("templates should compile");
    let context = RenderContext::new(vec![
        source("warehouse", Some("Warehouse"), "events", true),
        source("app", Some("App"), "users", true),
    ]);
    let RenderedArtifact::Directory(files) = renderer
        .render_with_format(
            &context,
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect("multi-source OKF bundle should render")
    else {
        panic!("OKF should render a directory")
    };

    let root = files[&"index.md".parse::<ArtifactPath>().expect("valid path")]
        .as_text()
        .expect("root index should be text");
    assert!(
        root.find("warehouse/index.md") < root.find("app/index.md"),
        "root links should retain render-context order: {root}"
    );
}

#[test]
fn okf_semantic_types_are_encoded_as_yaml_safe_scalars() {
    let context = RenderContext::new(vec![source_with_concept_type(
        "app",
        None,
        "users",
        true,
        "Database \"Quoted\" Type: safe",
    )]);
    let RenderedArtifact::Directory(files) = Renderer::embedded(TEST_TEMPLATES)
        .expect("templates should compile")
        .render_with_format(
            &context,
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect("OKF bundle should render")
    else {
        panic!("OKF should render a directory")
    };
    let concept = files[&"app/widgets/main.users.md"
        .parse::<ArtifactPath>()
        .expect("valid path")]
        .as_text()
        .expect("concept should be text");

    assert!(concept.starts_with("---\ntype: \"Database \\\"Quoted\\\" Type: safe\"\n"));
}

#[test]
fn okf_rejects_non_markdown_concept_paths() {
    let data = TestData {
        object_heading: "###",
        widgets: Vec::new(),
    };
    let object = TestObject {
        qualified_name: "`main.users`".to_string(),
        file_name: "main.users.txt".to_string(),
        definition: "Definition".to_string(),
    };
    let source = RenderSource::builder(
        "app",
        "test",
        (
            TEST_TEMPLATES[0].template_name,
            TEST_TEMPLATES[1].template_name,
        ),
        data,
    )
    .nested(true)
    .objects(vec![RenderObject::new(
        "widgets/main.users.txt",
        ConceptType::new("Database Widget"),
        TEST_TEMPLATES[2].template_name,
        object,
    )])
    .build();

    let error = Renderer::embedded(TEST_TEMPLATES)
        .expect("templates should compile")
        .render_with_format(
            &RenderContext::new(vec![source]),
            RenderFormat::Okf {
                version: OkfVersion::V0_2,
                knowledge: &OkfKnowledge::default(),
            },
        )
        .expect_err("OKF concepts must be Markdown documents");

    assert!(matches!(
        error,
        RenderError::InvalidOkfConceptPath(path) if path == "app/widgets/main.users.txt"
    ));
}

#[test]
fn okf_rejects_reserved_concept_filenames_at_any_depth() {
    for reserved in ["index.md", "log.md"] {
        let data = TestData {
            object_heading: "###",
            widgets: Vec::new(),
        };
        let object = TestObject {
            qualified_name: format!("`main.{reserved}`"),
            file_name: reserved.to_string(),
            definition: "Definition".to_string(),
        };
        let path = format!("widgets/{reserved}");
        let source = RenderSource::builder(
            "app",
            "test",
            (
                TEST_TEMPLATES[0].template_name,
                TEST_TEMPLATES[1].template_name,
            ),
            data,
        )
        .nested(true)
        .objects(vec![RenderObject::new(
            &path,
            ConceptType::new("Database Widget"),
            TEST_TEMPLATES[2].template_name,
            object,
        )])
        .build();

        let error = Renderer::embedded(TEST_TEMPLATES)
            .expect("templates should compile")
            .render_with_format(
                &RenderContext::new(vec![source]),
                RenderFormat::Okf {
                    version: OkfVersion::V0_2,
                    knowledge: &OkfKnowledge::default(),
                },
            )
            .expect_err("OKF reserved names must not become concepts");

        assert!(matches!(
            error,
            RenderError::ReservedOkfPath(path)
                if path == format!("app/widgets/{reserved}")
        ));
    }
}

#[test]
fn text_artifact_content_exposes_exact_text_and_bytes() {
    let text = ArtifactContent::Text("naïve schema".to_string());

    assert_eq!(text.as_text(), Some("naïve schema"));
    assert_eq!(text.as_bytes(), "naïve schema".as_bytes());
}

#[test]
fn binary_artifact_content_exposes_bytes_without_lossy_text() {
    let binary = ArtifactContent::Binary(vec![0xFF, 0x00]);

    assert_eq!(binary.as_text(), None);
    assert_eq!(binary.as_bytes(), [0xFF, 0x00]);
}

#[test]
fn rendered_artifact_accessors_preserve_the_physical_shape() {
    let text = ArtifactContent::Text("schema".to_string());

    let file = RenderedArtifact::File(text.clone());
    assert_eq!(file.as_file(), Some(&text));
    assert_eq!(file.as_file_bytes(), Some("schema".as_bytes()));
    assert!(RenderedArtifact::Directory(Default::default())
        .as_file()
        .is_none());
}

#[test]
fn strict_undefined_template_values_fail_with_template_and_line_context() {
    const INVALID_TEMPLATES: &[TemplateFile] = &[
        TemplateFile::new(
            "single_file/backends/test/source.md.j2",
            "backends/test/single_file/source.md.j2",
            "{{ source.data.missing_value }}",
        ),
        TEST_TEMPLATES[1],
        TEST_TEMPLATES[2],
    ];
    let renderer = Renderer::embedded(INVALID_TEMPLATES).expect("templates should compile");
    let error = renderer
        .render(&RenderContext::new(vec![source(
            "app", None, "users", false,
        )]))
        .expect_err("undefined backend data must fail loudly");
    let message = error.to_string();

    assert!(
        message.contains("backends/test/single_file/source.md.j2"),
        "{message}"
    );
    assert!(message.contains("could not render include"), "{message}");
    assert!(message.contains("database.md.j2:9"), "{message}");
}

#[test]
fn invalid_template_syntax_reports_the_owning_template_and_line() {
    const INVALID_TEMPLATES: &[TemplateFile] = &[
        TemplateFile::new(
            "single_file/backends/test/source.md.j2",
            "backends/test/single_file/source.md.j2",
            "line one\n{% if source %}",
        ),
        TEST_TEMPLATES[1],
        TEST_TEMPLATES[2],
    ];

    let error = Renderer::embedded(INVALID_TEMPLATES)
        .err()
        .expect("invalid template syntax should fail compilation");
    let message = error.to_string();

    assert!(
        message.contains("backends/test/single_file/source.md.j2"),
        "{message}"
    );
    assert!(message.contains(":2)"), "{message}");
}

#[test]
fn custom_profile_names_cannot_escape_or_ambiguously_address_the_root() {
    let root = tempfile::tempdir().expect("template root should be created");

    for profile in [
        "",
        "../agent",
        "agent/profile",
        "agent.profile",
        "agent profile",
    ] {
        let error = Renderer::from_template_root(root.path(), profile, TEST_TEMPLATES)
            .err()
            .expect("unsafe profile name should fail before reading templates");
        assert!(
            matches!(error, RenderError::InvalidProfile(ref value) if value == profile),
            "profile {profile:?} returned {error}"
        );
    }
}
