//! The case harness contract, driven by a scripted fake interface so every
//! lifecycle guard can be made to fail deliberately.

use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use rstest::rstest;

use super::*;

const ACCEPT: &str = "just cases-update";
const CONFIG: &str = "[artifact]\ndestination = \"out\"\n";

/// A miniature product: render writes `<destination>/a.txt` and a binary
/// `b.bin` beside the configuration; verify compares them byte for byte.
#[derive(Default)]
struct Fake {
    kind: Option<InterfaceKind>,
    fail_with_root: bool,
    write_on_failure: bool,
    nondeterministic: bool,
    leak_root: bool,
    blind_verify: bool,
    rewriting_verify: bool,
    transcript: bool,
    renders: Cell<u32>,
}

impl Fake {
    fn destination(config: &Path) -> PathBuf {
        let table: toml::Table = toml::from_str(&fs::read_to_string(config).unwrap()).unwrap();
        let name = table["artifact"]["destination"]
            .as_str()
            .unwrap()
            .to_owned();
        config.parent().unwrap().join(name)
    }

    fn fresh(&self, config: &Path) -> BTreeMap<&'static str, Vec<u8>> {
        let mut text = String::from("alpha\n");
        if self.nondeterministic {
            text.push_str(&format!("render {}\n", self.renders.get()));
        }
        if self.leak_root {
            text.push_str(&config.parent().unwrap().to_string_lossy());
        }
        BTreeMap::from([
            ("a.txt", text.into_bytes()),
            ("b.bin", vec![0, 159, 146, 150]),
        ])
    }
}

impl Interface for Fake {
    fn kind(&self) -> InterfaceKind {
        self.kind.unwrap_or(InterfaceKind::Library)
    }

    fn render(&self, config: &Path, environment: &BTreeMap<String, String>) -> Invocation {
        self.renders.set(self.renders.get() + 1);
        let transcript = self.transcript.then(|| Transcript {
            status: i32::from(self.fail_with_root),
            stdout: format!("rendered with {}\n", environment.len()),
            stderr: String::new(),
        });
        if self.fail_with_root {
            if self.write_on_failure {
                fs::write(config.with_file_name("partial.txt"), "partial").unwrap();
            }
            return Invocation {
                result: Err(format!("error: cannot read `{}`\n", config.display())),
                transcript,
            };
        }
        let destination = Self::destination(config);
        let _ = fs::remove_dir_all(&destination);
        fs::create_dir_all(&destination).unwrap();
        for (name, bytes) in self.fresh(config) {
            fs::write(destination.join(name), bytes).unwrap();
        }
        Invocation {
            result: Ok(destination),
            transcript,
        }
    }

    fn verify(
        &self,
        config: &Path,
        _environment: &BTreeMap<String, String>,
    ) -> Result<Freshness, String> {
        let destination = Self::destination(config);
        let mut changes = Vec::new();
        for (name, bytes) in self.fresh(config) {
            if fs::read(destination.join(name)).ok().as_deref() != Some(bytes.as_slice()) {
                changes.push((name.to_owned(), ChangeKind::Modified));
                if self.rewriting_verify {
                    fs::write(destination.join(name), &bytes).unwrap();
                }
            }
        }
        Ok(if changes.is_empty() || self.blind_verify {
            Freshness::Fresh
        } else {
            Freshness::Drifted(changes)
        })
    }
}

/// One committed case folder in a temporary tree.
struct Folder {
    root: tempfile::TempDir,
}

impl Folder {
    fn new(manifest: &str) -> Self {
        let folder = Self {
            root: tempfile::tempdir().unwrap(),
        };
        folder.write("cases/demo/case.toml", manifest);
        folder.write("cases/demo/dbmd.toml", CONFIG);
        folder
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) {
        let path = self.root.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn cases(&self) -> PathBuf {
        self.root.path().join("cases")
    }

    fn expected(&self) -> PathBuf {
        self.cases().join("demo/expected")
    }

    fn load(&self) -> anyhow::Result<Case> {
        Case::load(&self.cases().join("demo/case.toml"), &self.cases(), ACCEPT)
    }

    fn run(&self, fake: &Fake, mode: UpdateMode) -> anyhow::Result<()> {
        run_case(&self.load()?, fake, mode)
    }
}

fn manifest(expect: &str, extra: &str) -> String {
    format!("summary = \"demo\"\ninterface = \"library\"\nexpect = \"{expect}\"\n{extra}")
}

fn message(result: anyhow::Result<()>) -> String {
    format!("{:#}", result.expect_err("the case should fail"))
}

// Manifest parsing

#[test]
fn a_case_without_artifacts_renders_its_configuration_unchanged() {
    let case = Folder::new(&manifest("artifact", "")).load().unwrap();

    assert_eq!(case.name, "demo");
    assert_eq!(case.runs.len(), 1);
    assert_eq!(case.runs[0].name, "default");
    assert!(case.runs[0].artifact.is_none());
}

#[test]
fn each_declared_artifact_becomes_an_ordered_run_with_its_table() {
    let case = Folder::new(&manifest(
        "artifact",
        "[[artifact]]\nname = \"zeta\"\ndestination = \"z\"\n[[artifact]]\nname = \"alpha\"\nformat = { kind = \"x\" }\ndestination = \"a\"\n",
    ))
    .load()
    .unwrap();

    let names = case
        .runs
        .iter()
        .map(|run| run.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["zeta", "alpha"]);
    let table = case.runs[1].artifact.as_ref().unwrap();
    assert_eq!(table["destination"].as_str(), Some("a"));
    assert!(!table.contains_key("name"));
}

#[rstest]
#[case::unknown_key(manifest("artifact", "mode = \"fast\"\n"), "unknown field `mode`")]
#[case::unknown_expectation(manifest("panic", ""), "unknown variant `panic`")]
#[case::unknown_interface(
    "summary = \"demo\"\ninterface = \"grpc\"\nexpect = \"artifact\"\n".into(),
    "unknown variant `grpc`"
)]
#[case::missing_interface("summary = \"demo\"\nexpect = \"artifact\"\n".into(), "missing field `interface`")]
#[case::blank_summary(manifest("artifact", "").replace("demo", " "), "summary")]
#[case::traversal(manifest("artifact", "config = \"../dbmd.toml\"\n"), "traversal")]
#[case::missing_config(manifest("artifact", "config = \"other.toml\"\n"), "does not exist")]
#[case::duplicate_run(
    manifest("artifact", "[[artifact]]\nname = \"a\"\n[[artifact]]\nname = \"a\"\n"),
    "repeats run `a`"
)]
#[case::unsafe_run_name(manifest("artifact", "[[artifact]]\nname = \"../a\"\n"), "run name")]
#[case::duplicate_source(
    manifest(
        "artifact",
        "[[source]]\nid = \"app\"\nbackend = \"sqlite\"\nschema_dir = \"s\"\n[[source]]\nid = \"app\"\nbackend = \"duckdb\"\nschema_dir = \"t\"\n"
    ),
    "repeats source `app`"
)]
fn invalid_manifests_are_rejected_with_the_case_name(#[case] text: String, #[case] expected: &str) {
    let error = format!(
        "{:#}",
        Folder::new(&text).load().expect_err("manifest is invalid")
    );

    assert!(error.contains("case `demo`"), "{error}");
    assert!(error.contains(expected), "{error}");
}

// Success lifecycle

#[test]
fn update_mode_writes_goldens_derived_from_the_declared_runs() {
    let folder = Folder::new(&manifest(
        "artifact",
        "[[artifact]]\nname = \"first\"\ndestination = \"one\"\n[[artifact]]\nname = \"second\"\ndestination = \"two\"\n",
    ));
    folder.write("cases/demo/expected/stale.txt", "removed by update");

    folder.run(&Fake::default(), UpdateMode::Update).unwrap();

    let goldens = ArtifactTree::read_dir_or_empty(&folder.expected()).unwrap();
    let paths = goldens
        .iter()
        .map(|(path, _)| path.to_path_buf())
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        [
            "first/artifact/one/a.txt",
            "first/artifact/one/b.bin",
            "second/artifact/two/a.txt",
            "second/artifact/two/b.bin",
        ]
        .map(PathBuf::from)
    );
    folder.run(&Fake::default(), UpdateMode::Check).unwrap();
}

#[test]
fn check_mode_reports_a_structured_diff_and_the_accept_command() {
    let folder = Folder::new(&manifest("artifact", ""));
    folder.run(&Fake::default(), UpdateMode::Update).unwrap();
    folder.write("cases/demo/expected/default/artifact/out/a.txt", "golden\n");
    folder.write("cases/demo/expected/default/artifact/out/b.bin", [1, 2]);
    folder.write("cases/demo/expected/default/orphan.txt", "orphan");
    fs::remove_file(folder.expected().join("default/artifact/out/b.bin")).unwrap();
    folder.write("cases/demo/expected/default/artifact/out/b.bin", [1, 2, 3]);

    let error = message(folder.run(&Fake::default(), UpdateMode::Check));

    assert!(
        error.contains("case `demo` differs from its goldens"),
        "{error}"
    );
    assert!(
        error.contains("not produced  default/orphan.txt"),
        "{error}"
    );
    assert!(
        error.contains("changed       default/artifact/out/a.txt"),
        "{error}"
    );
    assert!(error.contains("-golden\n+alpha"), "{error}");
    assert!(
        error.contains("binary content: golden 3 bytes, actual 4 bytes"),
        "{error}"
    );
    assert!(
        error.contains("accept it with `just cases-update`"),
        "{error}"
    );
}

#[test]
fn produced_files_without_goldens_are_reported_as_unexpected() {
    let folder = Folder::new(&manifest("artifact", ""));

    let error = message(folder.run(&Fake::default(), UpdateMode::Check));

    assert!(
        error.contains("unexpected    default/artifact/out/a.txt"),
        "{error}"
    );
}

#[test]
fn check_mode_never_writes_the_committed_folder() {
    let folder = Folder::new(&manifest("artifact", ""));
    let before = ArtifactTree::read_dir_or_empty(&folder.cases()).unwrap();

    let _ = folder.run(&Fake::default(), UpdateMode::Check);

    assert_eq!(
        ArtifactTree::read_dir_or_empty(&folder.cases()).unwrap(),
        before
    );
}

#[test]
fn process_transcripts_become_status_and_stream_goldens() {
    let folder = Folder::new(&manifest("artifact", "").replace("library", "cli"));
    let fake = Fake {
        kind: Some(InterfaceKind::Cli),
        transcript: true,
        ..Fake::default()
    };

    folder.run(&fake, UpdateMode::Update).unwrap();

    let expected = folder.expected().join("default");
    assert_eq!(
        fs::read_to_string(expected.join("status.txt")).unwrap(),
        "0\n"
    );
    assert_eq!(
        fs::read_to_string(expected.join("stdout.txt")).unwrap(),
        "rendered with 0\n"
    );
    assert_eq!(fs::read_to_string(expected.join("stderr.txt")).unwrap(), "");
}

#[rstest]
#[case::nondeterministic(Fake { nondeterministic: true, ..Fake::default() }, "a second render is not byte-identical")]
#[case::leaked_path(Fake { leak_root: true, ..Fake::default() }, "temporary-path")]
#[case::undetected_drift(Fake { blind_verify: true, ..Fake::default() }, "verify reported Fresh")]
#[case::rewriting_verify(Fake { rewriting_verify: true, ..Fake::default() }, "verify rewrote the drifted artifact")]
fn success_guards_fail_the_case(#[case] fake: Fake, #[case] expected: &str) {
    let folder = Folder::new(&manifest("artifact", ""));

    let error = message(folder.run(&fake, UpdateMode::Update));

    assert!(error.contains("case `demo` run `default`"), "{error}");
    assert!(error.contains(expected), "{error}");
}

#[test]
fn environment_expands_the_project_placeholder_and_reaches_the_interface() {
    let folder = Folder::new(&manifest("artifact", "[env]\nDB = \"{project}/app.db\"\n"));
    let case = folder.load().unwrap();
    let project = CaseProject::materialize(&case).unwrap();

    assert_eq!(
        project.environment()["DB"],
        format!("{}/app.db", project.root().display())
    );
}

#[test]
fn embedded_sources_are_created_at_their_configured_path() {
    let folder = Folder::new(&manifest(
        "artifact",
        "[[source]]\nid = \"app\"\nbackend = \"sqlite\"\nschema_dir = \"schema\"\n",
    ));
    folder.write(
        "cases/demo/dbmd.toml",
        format!("[sources.app]\npath = \"data/app.db\"\n{CONFIG}"),
    );
    folder.write(
        "cases/demo/schema/001.sql",
        "CREATE TABLE users (id INTEGER);",
    );
    let project = CaseProject::materialize(&folder.load().unwrap()).unwrap();

    let connection = rusqlite::Connection::open(project.root().join("data/app.db")).unwrap();
    let tables: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'users'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 1);
}

// Error lifecycle

#[test]
fn error_cases_record_the_normalized_diagnostic() {
    let folder = Folder::new(&manifest("error", ""));
    let fake = Fake {
        fail_with_root: true,
        ..Fake::default()
    };

    folder.run(&fake, UpdateMode::Update).unwrap();

    assert_eq!(
        fs::read_to_string(folder.expected().join("default/error.txt")).unwrap(),
        "error: cannot read `[PROJECT]/dbmd.toml`\n"
    );
}

#[test]
fn an_error_case_that_renders_fails() {
    let folder = Folder::new(&manifest("error", ""));

    let error = message(folder.run(&Fake::default(), UpdateMode::Update));

    assert!(error.contains("the case expects an error"), "{error}");
}

#[test]
fn a_failed_render_must_not_change_the_project() {
    let folder = Folder::new(&manifest("error", ""));
    let fake = Fake {
        fail_with_root: true,
        write_on_failure: true,
        ..Fake::default()
    };

    let error = message(folder.run(&fake, UpdateMode::Update));

    assert!(
        error.contains("the failed render changed the project"),
        "{error}"
    );
    assert!(error.contains("unexpected    partial.txt"), "{error}");
}

#[test]
fn a_case_for_another_interface_names_the_tree_it_belongs_to() {
    let folder = Folder::new(&manifest("artifact", "").replace("library", "cli"));

    let error = message(folder.run(&Fake::default(), UpdateMode::Check));

    assert!(
        error.contains("declares interface `cli`, but this suite drives `library`"),
        "{error}"
    );
}

// Case tree inventory

#[test]
fn every_file_must_belong_to_a_case_folder() {
    let folder = Folder::new(&manifest("artifact", ""));
    folder.write("cases/stray.txt", "orphan");
    folder.write("cases/demo/inputs/case.toml", "nested");

    let error = format!("{:#}", assert_case_tree(&folder.cases()).unwrap_err());

    assert!(
        error.contains("`stray.txt` is outside any case folder"),
        "{error}"
    );
    assert!(error.contains("nested case `demo/inputs`"), "{error}");
}

#[test]
fn a_tree_without_cases_is_rejected() {
    let root = tempfile::tempdir().unwrap();

    let error = format!("{:#}", assert_case_tree(root.path()).unwrap_err());

    assert!(error.contains("holds no cases"), "{error}");
}

// Normalization

#[test]
fn normalization_replaces_the_canonical_root_before_its_shorter_alias() {
    let root = tempfile::tempdir().unwrap();
    let canonical = root.path().canonicalize().unwrap();
    let normalizer = Normalizer::for_project(root.path());

    let text = normalizer.apply(&format!(
        "{}/a and {}/b",
        canonical.display(),
        root.path().display()
    ));

    assert_eq!(text, "[PROJECT]/a and [PROJECT]/b");
}
