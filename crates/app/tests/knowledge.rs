//! Authored OKF inputs are validated before connections and materialized exactly.

mod support;

use std::{collections::BTreeMap, fs};

use dbmd_app::{
    doctor, explain, render, verify, ArtifactChangeKind, DiagnosticStage, DiagnosticStatus,
    DoctorRequest, ExplainRequest, RenderRequest, VerifyRequest,
};
use rstest::rstest;
use support::TestProject;

const CONCEPT: &str =
    "---\ntype: Metric\ntitle: Active users\n---\n# Active users\n\nThe active population.\n";

#[rstest]
#[case::metadata("metadata = \"missing.toml\"")]
#[case::content("content = \"missing-content\"")]
fn missing_knowledge_inputs_fail_before_opening_the_database(#[case] fields: &str) {
    let project = TestProject::new();
    project.okf_config(fields, "bundle");

    let error = render(project.request()).expect_err("missing authored input should fail locally");

    assert!(
        error.to_string().contains("failed to read OKF input"),
        "{error}"
    );
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn malformed_metadata_errors_never_echo_authored_values() {
    let project = TestProject::new();
    project.okf_config("metadata = \"metadata.toml\"", "bundle");
    project.write(
        "metadata.toml",
        "[defaults]\ntitle = \"FAKE_SECRET_VALUE\"\ntags = [\"unfinished\"",
    );

    let error = render(project.request()).expect_err("malformed metadata should fail locally");

    let message = format!("{error:?}\n{error}");
    assert!(message.contains("invalid OKF metadata TOML"), "{message}");
    assert!(message.contains("line 3"), "{message}");
    assert!(!message.contains("FAKE_SECRET_VALUE"), "{message}");
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn authored_metadata_concepts_and_assets_render_exactly_and_deterministically() {
    let project = TestProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    let config = project.okf_config(
        "metadata = \"metadata.toml\"\ncontent = \"authored\"",
        "bundle",
    );
    project.write("metadata.toml", "[concepts.\"app/tables/main.users\"]\ntitle = \"Customer identities\"\ntags = [\"identity\"]\n");
    project.write("authored/zeta/active.md", CONCEPT);
    project.write("authored/alpha/query.sql", "SELECT count(*) FROM users;\n");
    project.write(
        "authored/alpha/shape.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n",
    );
    project.write("authored/alpha/opaque.bin", [0xff, 0, 0xfe, 128]);

    let first = render(project.request()).expect("complete authored knowledge should render");
    let generated =
        fs::read_to_string(project.path().join("bundle/app/tables/main.users.md")).unwrap();
    assert!(
        generated.contains("title: \"Customer identities\""),
        "{generated}"
    );
    assert!(generated.contains("- \"identity\""), "{generated}");
    assert_eq!(
        fs::read_to_string(project.path().join("bundle/zeta/active.md")).unwrap(),
        CONCEPT
    );
    assert_eq!(
        fs::read_to_string(project.path().join("bundle/alpha/query.sql")).unwrap(),
        "SELECT count(*) FROM users;\n"
    );
    assert_eq!(
        fs::read_to_string(project.path().join("bundle/alpha/shape.svg")).unwrap(),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n"
    );
    assert_eq!(
        fs::read(project.path().join("bundle/alpha/opaque.bin")).unwrap(),
        [0xff, 0, 0xfe, 128]
    );
    let second = render(project.request()).expect("repeat render should succeed");
    let report = verify(VerifyRequest::with_environment(config, BTreeMap::new())).unwrap();
    assert_eq!(first, second);
    assert!(report.is_fresh());
}

#[test]
fn nested_configuration_resolves_knowledge_paths_from_its_own_directory() {
    let project = TestProject::new();
    project.create_dir("project");
    project.sqlite(
        "project/app.db",
        "CREATE TABLE users (id INTEGER PRIMARY KEY);",
    );
    project.write("project/authored/active.md", CONCEPT);
    let config = project.write("project/dbmd.toml", "[sources.app]\nbackend = \"sqlite\"\npath = \"app.db\"\n[artifact]\nformat = {kind = \"okf\", version = \"0.2\", content = \"authored\"}\ndestination = {directory = \"bundle\"}\n");

    let report = render(RenderRequest::with_environment(config, BTreeMap::new())).unwrap();

    assert_eq!(
        report.output.path(),
        Some(project.path().join("project/bundle").as_path())
    );
    assert_eq!(
        fs::read_to_string(project.path().join("project/bundle/active.md")).unwrap(),
        CONCEPT
    );
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn metadata_input_must_be_a_regular_file() {
    let project = TestProject::new();
    project.okf_config("metadata = \"metadata\"", "bundle");
    project.create_dir("metadata");

    let error = render(project.request()).expect_err("metadata directory is not a document");

    assert!(error.to_string().contains("regular file"), "{error}");
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn content_input_must_be_a_directory() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.write("authored", CONCEPT);

    let error = render(project.request()).expect_err("content file is not a directory tree");

    assert!(error.to_string().contains("directory"), "{error}");
    assert!(!project.path().join("app.db").exists());
}

#[rstest]
#[case::non_utf8("active.md", &[255, 254], "valid UTF-8")]
#[case::malformed_frontmatter("active.md", b"---\ntype: [\n---\nInvalid", "frontmatter")]
#[case::missing_type("active.md", b"---\ntitle: Active\n---\nBody", "frontmatter")]
#[case::reserved_index("index.md", b"# Manual index\n", "index.md is generated")]
fn invalid_authored_documents_fail_before_connections(
    #[case] name: &str,
    #[case] content: &[u8],
    #[case] expected: &str,
) {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.write(format!("authored/{name}"), content);

    let error =
        render(project.request()).expect_err("authored document must validate in preflight");

    assert!(error.to_string().contains(expected), "{error}");
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn invalid_metadata_utf8_is_rejected_without_lossy_decoding() {
    let project = TestProject::new();
    project.okf_config("metadata = \"metadata.toml\"", "bundle");
    project.write("metadata.toml", [255, 254]);

    let error = render(project.request()).expect_err("metadata must be UTF-8");

    assert!(error.to_string().contains("valid UTF-8"), "{error}");
}

#[rstest]
#[case::equal("authored", "authored")]
#[case::input_inside_output("bundle/authored", "bundle")]
#[case::output_inside_input("authored", "authored/bundle")]
fn canonical_output_cannot_own_authored_input_paths(#[case] content: &str, #[case] output: &str) {
    let project = TestProject::new();
    project.okf_config(&format!("content = {content:?}"), output);
    let original = project.write(format!("{content}/active.md"), CONCEPT);

    let error = render(project.request()).expect_err("input and output ownership must be disjoint");

    assert!(
        error.to_string().contains("overlaps artifact destination"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(original).unwrap(), CONCEPT);
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn metadata_cannot_live_inside_the_replaced_output_tree() {
    let project = TestProject::new();
    project.okf_config("metadata = \"bundle/metadata.toml\"", "bundle");
    project.write("bundle/metadata.toml", "[defaults]\ntags = [\"catalog\"]");

    let error = render(project.request()).expect_err("metadata is authored input");

    assert!(
        error.to_string().contains("overlaps artifact destination"),
        "{error}"
    );
    assert!(project.path().join("bundle/metadata.toml").is_file());
}

#[test]
fn alternate_output_cannot_replace_authored_inputs() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.write("authored/active.md", CONCEPT);

    let error = render(project.request().with_output_path("authored"))
        .expect_err("effective destination must not own input");

    assert!(
        error.to_string().contains("overlaps artifact destination"),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(project.path().join("authored/active.md")).unwrap(),
        CONCEPT
    );
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn alternate_output_does_not_bypass_canonical_input_ownership() {
    let project = TestProject::new();
    project.okf_config("content = \"bundle/authored\"", "bundle");
    project.write("bundle/authored/active.md", CONCEPT);

    let error = render(project.request().with_output_path("preview"))
        .expect_err("canonical ownership must remain safe under an override");

    assert!(
        error.to_string().contains("overlaps artifact destination"),
        "{error}"
    );
    assert!(!project.path().join("preview").exists());
}

#[test]
fn alternate_output_requires_canonical_environment_for_knowledge_ownership_checks() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "${CANONICAL_BUNDLE}");
    project.write("authored/active.md", CONCEPT);

    let error = render(project.request().with_output_path("preview"))
        .expect_err("unknown canonical ownership cannot be accepted for authored inputs");

    assert!(error.to_string().contains("CANONICAL_BUNDLE"), "{error}");
    assert!(!project.path().join("preview").exists());
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn canonical_environment_expansion_is_checked_even_with_alternate_output() {
    let project = TestProject::new();
    let config = project.okf_config("content = \"authored\"", "${CANONICAL_BUNDLE}");
    project.write("authored/active.md", CONCEPT);
    let request = RenderRequest::with_environment(
        config,
        BTreeMap::from([("CANONICAL_BUNDLE".into(), "authored".into())]),
    );

    let error = render(request.with_output_path("preview"))
        .expect_err("canonical overlap cannot be hidden in an environment reference");

    assert!(
        error.to_string().contains("overlaps artifact destination"),
        "{error}"
    );
    assert!(!project.path().join("preview").exists());
}

#[test]
fn malformed_input_preserves_the_previous_complete_output() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.write("authored/active.md", "not a concept");
    project.write("bundle/previous.md", "Previously generated content\n");
    project.write("bundle/assets/previous.bin", [255, 0, 128]);

    assert!(render(project.request()).is_err());

    assert_eq!(
        fs::read_to_string(project.path().join("bundle/previous.md")).unwrap(),
        "Previously generated content\n"
    );
    assert_eq!(
        fs::read(project.path().join("bundle/assets/previous.bin")).unwrap(),
        [255, 0, 128]
    );
    assert_eq!(
        fs::read_dir(project.path().join("bundle")).unwrap().count(),
        2
    );
}

#[test]
fn changed_authored_documents_and_assets_produce_read_only_drift() {
    let project = TestProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    let config = project.okf_config("content = \"authored\"", "bundle");
    project.write("authored/active.md", CONCEPT);
    project.write("authored/opaque.bin", [255, 0, 128]);
    render(project.request()).unwrap();
    project.write(
        "authored/active.md",
        CONCEPT.replace("active population", "current population"),
    );
    project.write("authored/opaque.bin", [254, 0, 128]);

    let report = verify(VerifyRequest::with_environment(config, BTreeMap::new())).unwrap();

    assert!(!report.is_fresh());
    assert!(report
        .changes
        .iter()
        .any(|change| change.path == "active.md" && change.kind == ArtifactChangeKind::Modified));
    assert!(report
        .changes
        .iter()
        .any(|change| change.path == "opaque.bin" && change.kind == ArtifactChangeKind::Modified));
    assert_eq!(
        fs::read_to_string(project.path().join("bundle/active.md")).unwrap(),
        CONCEPT
    );
    assert_eq!(
        fs::read(project.path().join("bundle/opaque.bin")).unwrap(),
        [255, 0, 128]
    );
}

#[test]
fn authored_computation_assets_are_copied_without_executing_or_fetching() {
    let project = TestProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.okf_config("content = \"authored\"", "bundle");
    project.write(
        "authored/scripts/execute.sh",
        "#!/bin/sh\ntouch SHOULD_NOT_EXIST\n",
    );
    project.write("authored/computation.md", "---\ntype: Computation\ntitle: Read-only example\nruntime: sh\ncomputation: scripts/execute.sh\nresource: https://example.invalid/no-fetch\n---\nNever execute during render.\n");

    render(project.request()).unwrap();

    assert_eq!(
        fs::read_to_string(project.path().join("bundle/scripts/execute.sh")).unwrap(),
        "#!/bin/sh\ntouch SHOULD_NOT_EXIST\n"
    );
    assert!(!project.path().join("SHOULD_NOT_EXIST").exists());
    assert!(!project.path().join("authored/SHOULD_NOT_EXIST").exists());
}

#[test]
fn explain_discloses_knowledge_inputs_without_a_database() {
    let project = TestProject::new();
    let config = project.okf_config(
        "metadata = \"metadata.toml\"\ncontent = \"authored\"",
        "bundle",
    );
    project.write("metadata.toml", "[defaults]\ntags = [\"catalog\"]\n");
    project.write("authored/active.md", CONCEPT);

    let report = explain(ExplainRequest::with_environment(config, BTreeMap::new())).unwrap();

    assert_eq!(
        report.knowledge_inputs,
        [
            project.path().join("metadata.toml"),
            project.path().join("authored")
        ]
    );
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn explain_rejects_invalid_knowledge_instead_of_reporting_a_usable_plan() {
    let project = TestProject::new();
    let config = project.okf_config("content = \"authored\"", "bundle");
    project.write("authored/active.md", "untyped Markdown");

    let error = explain(ExplainRequest::with_environment(config, BTreeMap::new()))
        .expect_err("explain must validate authored knowledge before returning a plan");

    assert!(error.to_string().contains("frontmatter"), "{error}");
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn doctor_validates_authored_knowledge_without_connecting() {
    let project = TestProject::new();
    let config = project.okf_config("content = \"authored\"", "bundle");
    project.write("authored/active.md", CONCEPT);

    let report = doctor(DoctorRequest::with_environment(config, BTreeMap::new()));

    assert!(report.is_ready(), "{report:?}");
    assert!(report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.stage == DiagnosticStage::Knowledge
            && diagnostic.status == DiagnosticStatus::Passed));
    assert!(report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.stage == DiagnosticStage::Connection
            && diagnostic.status == DiagnosticStatus::Skipped));
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("bundle").exists());
}

#[test]
fn doctor_reports_invalid_knowledge_and_skips_explicit_connections() {
    let project = TestProject::new();
    let config = project.okf_config("content = \"missing\"", "bundle");

    let report =
        doctor(DoctorRequest::with_environment(config, BTreeMap::new()).with_connections());

    assert!(!report.is_ready());
    assert!(report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.stage == DiagnosticStage::Knowledge
            && diagnostic.status == DiagnosticStatus::Failed));
    assert!(report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.stage == DiagnosticStage::Connection
            && diagnostic.status == DiagnosticStatus::Skipped));
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn metadata_larger_than_one_mebibyte_fails_before_parsing_or_connection() {
    let project = TestProject::new();
    project.okf_config("metadata = \"metadata.toml\"", "bundle");
    let file = fs::File::create(project.path().join("metadata.toml")).unwrap();
    file.set_len(1024 * 1024 + 1).unwrap();
    drop(file);

    let error = render(project.request()).expect_err("metadata has a bounded read budget");

    assert!(error.to_string().contains("metadata byte limit"), "{error}");
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn metadata_at_the_size_limit_and_an_empty_content_tree_are_valid() {
    let project = TestProject::new();
    let config = project.okf_config(
        "metadata = \"metadata.toml\"\ncontent = \"authored\"",
        "bundle",
    );
    project.write("metadata.toml", " ".repeat(1024 * 1024));
    project.create_dir("authored");

    let report = explain(ExplainRequest::with_environment(config, BTreeMap::new()))
        .expect("the inclusive metadata limit and empty content tree should validate");

    assert_eq!(report.knowledge_inputs.len(), 2);
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn content_file_larger_than_sixteen_mebibytes_fails_before_connection() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.create_dir("authored");
    let file = fs::File::create(project.path().join("authored/large.bin")).unwrap();
    file.set_len(16 * 1024 * 1024 + 1).unwrap();
    drop(file);

    let error = render(project.request()).expect_err("each asset has a bounded read budget");

    assert!(
        error.to_string().contains("individual file byte limit"),
        "{error}"
    );
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn content_tree_larger_than_sixty_four_mebibytes_fails_before_connection() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.create_dir("authored");
    for index in 0..5 {
        let file = fs::File::create(project.path().join(format!("authored/{index}.bin"))).unwrap();
        file.set_len(16 * 1024 * 1024).unwrap();
    }

    let error = render(project.request()).expect_err("total authored bytes must remain bounded");

    assert!(
        error.to_string().contains("total content byte limit"),
        "{error}"
    );
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn excessive_directory_inventory_fails_before_unbounded_file_reads() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.create_dir("authored");
    for index in 0..4097 {
        fs::File::create(project.path().join(format!("authored/{index}.bin"))).unwrap();
    }

    let error = render(project.request()).expect_err("inventory collection must remain bounded");

    assert!(error.to_string().contains("tree entry limit"), "{error}");
    assert!(!project.path().join("app.db").exists());
}

#[test]
fn excessive_directory_depth_fails_before_connection() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    let mut path = project.create_dir("authored");
    for _ in 0..33 {
        path.push("nested");
    }
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("active.md"), CONCEPT).unwrap();

    let error = render(project.request()).expect_err("tree recursion must remain bounded");

    assert!(
        error.to_string().contains("directory depth limit"),
        "{error}"
    );
    assert!(!project.path().join("app.db").exists());
}

#[cfg(unix)]
#[rstest]
#[case::content_root("content = \"link\"", "authored", "link")]
#[case::metadata_root("metadata = \"link\"", "authored/metadata.toml", "link")]
#[case::content_descendant("content = \"authored\"", "original.md", "authored/link.md")]
#[case::content_ancestor("content = \"link/nested\"", "authored", "link")]
#[case::ancestor_before_parent_component("content = \"link/../authored\"", "authored", "link")]
fn symbolic_links_in_authored_input_paths_are_rejected(
    #[case] fields: &str,
    #[case] target: &str,
    #[case] link: &str,
) {
    let project = TestProject::new();
    project.okf_config(fields, "bundle");
    project.write("original.md", CONCEPT);
    project.write("authored/metadata.toml", "[defaults]\ntags = [\"catalog\"]");
    project.write("authored/nested/active.md", CONCEPT);
    std::os::unix::fs::symlink(project.path().join(target), project.path().join(link)).unwrap();

    let error = render(project.request()).expect_err("authored input symlinks are unsafe");

    assert!(error.to_string().contains("symbolic links"), "{error}");
    assert_eq!(
        fs::read_to_string(project.path().join("original.md")).unwrap(),
        CONCEPT
    );
    assert!(!project.path().join("app.db").exists());
}

#[cfg(unix)]
#[test]
fn absolute_external_inputs_cannot_hide_symlink_ancestors() {
    let project = TestProject::new();
    let external = TestProject::new();
    external.write("authored/nested/active.md", CONCEPT);
    std::os::unix::fs::symlink(
        external.path().join("authored"),
        external.path().join("alias"),
    )
    .unwrap();
    let content = toml::Value::String(
        external
            .path()
            .join("alias/nested")
            .to_str()
            .unwrap()
            .into(),
    );
    project.okf_config(&format!("content = {content}"), "bundle");

    let error =
        render(project.request()).expect_err("external paths must also reject symlink ancestors");

    assert!(error.to_string().contains("symbolic links"), "{error}");
    assert!(!project.path().join("app.db").exists());
}

#[cfg(unix)]
#[test]
fn special_files_are_rejected_without_opening_them() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.create_dir("authored");
    let _socket =
        std::os::unix::net::UnixListener::bind(project.path().join("authored/socket")).unwrap();

    let error = render(project.request()).expect_err("a socket is not an authored asset");

    assert!(
        error.to_string().contains("regular file or directory"),
        "{error}"
    );
    assert!(!project.path().join("app.db").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn non_utf8_artifact_filenames_are_rejected_without_lossy_conversion() {
    use std::os::unix::ffi::OsStringExt;

    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    let root = project.create_dir("authored");
    fs::write(root.join(std::ffi::OsString::from_vec(vec![255])), b"asset").unwrap();

    let error = render(project.request()).expect_err("artifact paths are portable UTF-8 strings");

    assert!(
        error.to_string().contains("filenames must be valid UTF-8"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn backslashes_in_artifact_filenames_are_rejected() {
    let project = TestProject::new();
    project.okf_config("content = \"authored\"", "bundle");
    project.write("authored/not\\portable.bin", [0]);

    let error = render(project.request())
        .expect_err("platform-dependent filenames cannot become artifact paths");

    assert!(
        error
            .to_string()
            .contains("portable relative artifact path"),
        "{error}"
    );
}
