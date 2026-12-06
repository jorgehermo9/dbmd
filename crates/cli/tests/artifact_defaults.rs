//! The compiled command resolves native defaults consistently across workflows.

#[allow(dead_code, reason = "other CLI test binaries use the DuckDB fixture")]
mod support;

use std::fs;

use rstest::rstest;
use support::CliProject;

const SOURCE: &str = "[sources.app]\nbackend = \"sqlite\"\npath = \"app.db\"\n";

#[rstest]
#[case::omitted("")]
#[case::empty_table("[artifact]")]
#[case::explicit_native("[artifact]\nformat = { kind = \"dbmd\" }")]
fn native_defaults_create_database_markdown_and_verify_fresh(#[case] artifact: &str) {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write("dbmd.toml", format!("{SOURCE}\n{artifact}"));

    let render = project.run(["render"]);
    let stderr = String::from_utf8(render.stderr).unwrap();
    assert!(render.status.success(), "{stderr}");
    assert!(stderr.is_empty());
    assert!(String::from_utf8(render.stdout)
        .unwrap()
        .contains("to ./DATABASE.md"));
    let contents = fs::read_to_string(project.path().join("DATABASE.md")).unwrap();
    assert!(contents.contains("`main.users`"));

    let verify = project.run(["verify"]);
    assert!(
        verify.status.success(),
        "{}",
        std::str::from_utf8(&verify.stderr).unwrap()
    );
    assert!(verify.stderr.is_empty());
    assert_eq!(
        String::from_utf8(verify.stdout).unwrap(),
        "Canonical artifact is fresh: ./DATABASE.md\n"
    );
    assert_eq!(
        fs::read_to_string(project.path().join("DATABASE.md")).unwrap(),
        contents
    );
}

#[rstest]
#[case::file("file", "schema.md", "schema.md", "single_document")]
#[case::directory("directory", "schema", "schema/tables/main.users.md", "objects")]
fn explicit_destination_overrides_native_defaults(
    #[case] shape: &str,
    #[case] path: &str,
    #[case] generated: &str,
    #[case] organization: &str,
) {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write(
        "dbmd.toml",
        format!("{SOURCE}\n[artifact]\ndestination = {{ {shape} = \"{path}\" }}"),
    );

    let render = project.run(["render"]);
    assert!(
        render.status.success(),
        "{}",
        String::from_utf8(render.stderr).unwrap()
    );
    assert!(project.path().join(generated).is_file());
    assert!(!project.path().join("DATABASE.md").exists());
    let explain = project.run(["explain"]);
    assert!(explain.status.success());
    let stdout = String::from_utf8(explain.stdout).unwrap();
    assert!(stdout.contains(&format!("{path} ({shape})")), "{stdout}");
    assert!(stdout.contains("Format: dbmd\n"), "{stdout}");
    assert!(
        stdout.contains(&format!("Organization: {organization}")),
        "{stdout}"
    );
    assert!(project.run(["verify"]).status.success());
}

#[test]
fn default_plan_explains_without_connecting() {
    let project = CliProject::new();
    project.write("dbmd.toml", SOURCE);

    let output = project.run(["explain"]);

    assert!(
        output.status.success(),
        "{}",
        std::str::from_utf8(&output.stderr).unwrap()
    );
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Canonical: ./DATABASE.md"), "{stdout}");
    assert!(
        stdout.contains("Effective: ./DATABASE.md (file)"),
        "{stdout}"
    );
    assert!(stdout.contains("Format: dbmd\n"), "{stdout}");
    assert!(stdout.contains("Profile: agent\n"), "{stdout}");
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("DATABASE.md").exists());
}

#[test]
fn default_source_selection_includes_every_source_in_stable_id_order() {
    let project = CliProject::new();
    project.write(
        "dbmd.toml",
        "[sources.zeta]\nbackend = \"sqlite\"\npath = \"zeta.db\"\n\
         [sources.alpha]\nbackend = \"sqlite\"\npath = \"alpha.db\"\n",
    );

    let output = project.run(["explain"]);

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("1. alpha (sqlite)\n  2. zeta (sqlite)"),
        "{stdout}"
    );
    assert_eq!(fs::read_dir(project.path()).unwrap().count(), 1);
}

#[test]
fn stdout_override_emits_default_native_text_without_creating_the_canonical_file() {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write("dbmd.toml", SOURCE);

    let output = project.run(["render", "--stdout"]);

    assert!(
        output.status.success(),
        "{}",
        std::str::from_utf8(&output.stderr).unwrap()
    );
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("`main.users`"));
    assert!(!stdout.contains("Rendered 1 source"));
    assert!(!project.path().join("DATABASE.md").exists());
}

#[test]
fn output_override_keeps_default_canonical_artifact_for_verify() {
    let project = CliProject::new();
    project.sqlite("app.db", "CREATE TABLE users (id INTEGER PRIMARY KEY);");
    project.write("dbmd.toml", SOURCE);

    let output = project.run(["render", "--output", "preview.md"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).unwrap()
    );
    assert!(project.path().join("preview.md").is_file());
    assert!(!project.path().join("DATABASE.md").exists());
    let explain = project.run(["explain", "--output", "preview.md"]);
    assert!(explain.status.success());
    let stdout = String::from_utf8(explain.stdout).unwrap();
    assert!(stdout.contains("Canonical: ./DATABASE.md"), "{stdout}");
    assert!(
        stdout.contains("Effective: ./preview.md (file)"),
        "{stdout}"
    );
    assert!(stdout.contains("Override: yes"), "{stdout}");
    let verify = project.run(["verify"]);
    assert_eq!(verify.status.code(), Some(1));
    assert!(String::from_utf8(verify.stderr)
        .unwrap()
        .contains("canonical artifact has drifted"));
}

#[test]
fn doctor_accepts_defaults_without_opening_the_database() {
    let project = CliProject::new();
    project.write("dbmd.toml", SOURCE);

    let output = project.run(["doctor"]);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).unwrap()
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Artifact format: dbmd"), "{stdout}");
    assert!(stdout.contains("destination: file"), "{stdout}");
    assert!(!project.path().join("app.db").exists());
    assert!(!project.path().join("DATABASE.md").exists());
}

#[test]
fn agent_guidance_uses_default_destination_without_credentials() {
    let project = CliProject::new();
    project.write(
        "dbmd.toml",
        "[sources.app]\nbackend = \"postgres\"\nurl = \"${ABSENT_DATABASE_URL}\"\n",
    );

    let output = project
        .command()
        .env_remove("ABSENT_DATABASE_URL")
        .args(["init", "agents"])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8(output.stderr).unwrap()
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("DATABASE.md"), "{stdout}");
    assert!(!stdout.contains("ABSENT_DATABASE_URL"));
    assert!(!project.path().join("DATABASE.md").exists());
}

#[rstest]
#[case::okf_missing_destination(
    "format = { kind = \"okf\", version = \"0.2\" }",
    "destination must declare exactly one"
)]
#[case::empty_destination("destination = {}", "destination must declare exactly one")]
#[case::conflicting_destination(
    "destination = { file = \"DATABASE.md\", directory = \"database\" }",
    "destination cannot declare both"
)]
#[case::unknown_kind("format = { kind = \"unknown\" }", "project configuration has")]
#[case::empty_format("format = {}", "project configuration has")]
#[case::wrong_format_type("format = 42", "project configuration has")]
#[case::missing_version("format = { kind = \"okf\" }", "missing required field")]
#[case::latest_version("format = { kind = \"okf\", version = \"latest\" }\ndestination = { directory = \"knowledge\" }", "does not support version `latest`")]
#[case::okf_file(
    "format = { kind = \"okf\", version = \"0.2\" }\ndestination = { file = \"DATABASE.md\" }",
    "does not support a `file` destination"
)]
fn explicit_invalid_settings_fail_before_connection(
    #[case] artifact: &str,
    #[case] expected: &str,
) {
    let project = CliProject::new();
    project.write("dbmd.toml", format!("{SOURCE}\n[artifact]\n{artifact}"));

    let output = project.run(["render"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains(expected), "{stderr}");
    assert!(!stderr.contains("failed to introspect"), "{stderr}");
    assert!(!project.path().join("app.db").exists());
    assert_eq!(fs::read_dir(project.path()).unwrap().count(), 1);
}
