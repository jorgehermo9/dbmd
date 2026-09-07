//! Native artifact defaults compose through each application operation.

mod support;

use std::{collections::BTreeMap, fs};

use dbmd_app::{
    doctor, explain, init_agents, render, verify, ArtifactShape, DiagnosticStage, DiagnosticStatus,
    DoctorRequest, ExplainDestination, ExplainRequest, ExplainedFormat, InitAgentsRequest,
    VerifyRequest,
};
use support::TestProject;

const SOURCE: &str = "[sources.app]\nbackend = \"sqlite\"\npath = \"app.db\"\n";

#[test]
fn default_artifact_renders_deterministically_and_verifies_fresh() {
    let project = TestProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    let config = project.config(SOURCE);

    let first = render(project.request()).expect("native defaults should render");
    let contents = fs::read(project.output_path()).expect("default artifact should exist");
    let second = render(project.request()).expect("default repeat render should succeed");
    let verification = verify(VerifyRequest::with_environment(config, BTreeMap::new()))
        .expect("default canonical artifact should verify");

    assert_eq!(first.output.path(), Some(project.output_path().as_path()));
    assert_eq!(first, second);
    assert_eq!(fs::read(project.output_path()).unwrap(), contents);
    assert!(String::from_utf8(contents)
        .unwrap()
        .contains("`main.users`"));
    assert!(verification.is_fresh());
    assert_eq!(verification.output_path, project.output_path());
}

#[test]
fn default_format_materializes_an_explicit_native_directory() {
    let project = TestProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.config(format!(
        "{SOURCE}\n[artifact]\ndestination = {{ directory = \"database\" }}"
    ));

    let report = render(project.request()).expect("native directory should render");

    assert_eq!(
        report.output.path(),
        Some(project.path().join("database").as_path())
    );
    assert!(project.path().join("database/index.md").is_file());
    assert!(project
        .path()
        .join("database/tables/main.users.md")
        .is_file());
    assert!(!project.output_path().exists());
}

#[test]
fn default_canonical_artifact_is_preserved_by_an_output_override() {
    let project = TestProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    let config = project.config(SOURCE);
    render(project.request()).expect("canonical render should succeed");
    let canonical = fs::read(project.output_path()).unwrap();

    let alternate = render(project.request().with_output_path("preview.md"))
        .expect("one-off output should render");
    let report = explain(
        ExplainRequest::with_environment(&config, BTreeMap::new()).with_output_path("preview.md"),
    )
    .expect("override should explain");
    let verification = verify(VerifyRequest::with_environment(config, BTreeMap::new()))
        .expect("verify should use canonical default");

    assert_eq!(
        alternate.output.path(),
        Some(project.path().join("preview.md").as_path())
    );
    assert_eq!(fs::read(project.output_path()).unwrap(), canonical);
    assert_eq!(report.canonical_output_display_path, project.output_path());
    assert!(report.output_overridden);
    assert!(verification.is_fresh());
    assert_eq!(verification.output_path, project.output_path());
}

#[test]
fn explain_resolves_defaults_without_opening_the_database() {
    let project = TestProject::new();
    let config = project.config(SOURCE);

    let report = explain(ExplainRequest::with_environment(config, BTreeMap::new()))
        .expect("default plan should resolve without connecting");

    assert_eq!(report.format, ExplainedFormat::Dbmd);
    assert_eq!(report.profile, "agent");
    assert_eq!(
        report.destination,
        ExplainDestination::Filesystem {
            display_path: project.output_path(),
            shape: ArtifactShape::File,
        }
    );
    assert_eq!(
        report.planned_display_files,
        Some(vec![project.output_path()])
    );
    assert!(!project.path().join("app.db").exists());
    assert!(!project.output_path().exists());
}

#[test]
fn doctor_checks_the_default_output_without_connecting() {
    let project = TestProject::new();
    let config = project.config(SOURCE);

    let report = doctor(DoctorRequest::with_environment(config, BTreeMap::new()));

    assert!(report.is_ready(), "{report:?}");
    assert!(report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.stage == DiagnosticStage::Output
            && diagnostic.status == DiagnosticStatus::Passed));
    assert!(report
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.stage == DiagnosticStage::Connection
            && diagnostic.status == DiagnosticStatus::Skipped));
    assert!(!project.path().join("app.db").exists());
    assert!(!project.output_path().exists());
}

#[test]
fn agent_guidance_resolves_default_path_without_source_environment() {
    let project = TestProject::new();
    let config =
        project.config("[sources.app]\nbackend = \"postgres\"\nurl = \"${ABSENT_DATABASE_URL}\"\n");

    let report = init_agents(InitAgentsRequest::new(config))
        .expect("agent guidance should only need the canonical default");

    assert_eq!(report.canonical_artifact, project.output_path());
    assert!(report.instructions.contains("DATABASE.md"));
    assert!(!report.instructions.contains("ABSENT_DATABASE_URL"));
    assert!(!report.changed);
    assert!(!project.output_path().exists());
}

#[test]
fn okf_without_destination_fails_doctor_before_connections() {
    let project = TestProject::new();
    let config = project.config(format!(
        "{SOURCE}\n[artifact]\nformat = {{ kind = \"okf\", version = \"0.2\" }}"
    ));

    let report =
        doctor(DoctorRequest::with_environment(config, BTreeMap::new()).with_connections());

    assert!(!report.is_ready());
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].stage, DiagnosticStage::Configuration);
    assert!(report.diagnostics[0]
        .message
        .contains("destination must declare exactly one"));
    assert!(!project.path().join("app.db").exists());
    assert!(!project.output_path().exists());
}
