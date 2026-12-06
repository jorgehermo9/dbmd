//! Declarative cases under `tests/cases/`, one generated test per folder.
//!
//! Each folder holds a `case.toml`, real project inputs, and the insta
//! snapshots its runs record. The suite lives in the CLI package because only
//! it can drive both interfaces: the application library and the compiled
//! binary. `build.rs` recompiles this target when the tree changes so new
//! folders are discovered. Scaffold with `just case-new`, accept snapshots
//! with `just cases-update` or `cargo insta review`, and read the coverage
//! matrix in `tests/cases/COVERAGE.md`.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use dbmd_app::{
    explain, render, verify, ArtifactChangeKind, ExplainDestination, ExplainRequest, RenderRequest,
    VerifyRequest,
};
use dbmd_test_support::cases::{
    assert_case_tree, run_case, Case, ChangeKind, Environment, Freshness, Interface, InterfaceKind,
};
use insta_cmd::assert_cmd_snapshot;
use rstest::rstest;

const COVERAGE: &str = "COVERAGE.md";
const DRIFT_HEADER: &str = "error: canonical artifact has drifted";

fn cases_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases")
}

fn error_chain(error: &dyn std::error::Error) -> String {
    let mut text = format!("error: {error}\n");
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(&format!("caused by: {cause}\n"));
        source = cause.source();
    }
    text
}

/// Resolves the configured destination through the credential-free explain
/// operation, so neither interface needs format-specific knowledge.
fn destination(config: &Path, environment: &Environment) -> Result<PathBuf, String> {
    let report = explain(ExplainRequest::with_environment(
        config,
        environment.clone(),
    ))
    .map_err(|error| error_chain(&error))?;
    match report.destination {
        ExplainDestination::Filesystem { display_path, .. } => Ok(if display_path.is_absolute() {
            display_path
        } else {
            config
                .parent()
                .expect("case configuration has a directory")
                .join(display_path)
        }),
        ExplainDestination::Stdout => Err("the artifact destination is standard output".into()),
    }
}

/// The application library.
struct Library;

impl Interface for Library {
    fn kind(&self) -> InterfaceKind {
        InterfaceKind::Library
    }

    fn render(
        &self,
        config: &Path,
        environment: &Environment,
        _snapshot: Option<&str>,
    ) -> Result<(), String> {
        render(RenderRequest::with_environment(config, environment.clone()))
            .map(drop)
            .map_err(|error| error_chain(&error))
    }

    fn verify(&self, config: &Path, environment: &Environment) -> Result<Freshness, String> {
        let report =
            verify(VerifyRequest::with_environment(config, environment.clone()).with_diff(true))
                .map_err(|error| error_chain(&error))?;
        if report.is_fresh() {
            return Ok(Freshness::Fresh);
        }
        Ok(Freshness::Drifted {
            changes: report
                .changes
                .into_iter()
                .map(|change| {
                    let kind = match change.kind {
                        ArtifactChangeKind::Added => ChangeKind::Added,
                        ArtifactChangeKind::Modified => ChangeKind::Modified,
                        ArtifactChangeKind::Deleted => ChangeKind::Deleted,
                    };
                    (change.path, kind)
                })
                .collect(),
            diff: report.diff,
        })
    }

    fn destination(&self, config: &Path, environment: &Environment) -> Result<PathBuf, String> {
        destination(config, environment)
    }
}

/// The compiled binary, run with exactly the case environment.
struct Cli<'a> {
    case_root: &'a Path,
}

impl Cli<'_> {
    fn command(directory: &Path, args: &[&str], environment: &Environment) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dbmd"));
        command
            .args(args)
            .current_dir(directory)
            .env_clear()
            .envs(environment);
        command
    }

    /// Snapshots a run through insta-cmd and returns its exit code, read back
    /// from the snapshot insta just verified or recorded.
    fn snapshot(&self, mut command: Command, name: &str) -> i32 {
        assert_cmd_snapshot!(name, command);
        let pending = self.case_root.join(format!("{name}.snap.new"));
        let stored = self.case_root.join(format!("{name}.snap"));
        let text = fs::read_to_string(if pending.is_file() { pending } else { stored })
            .expect("insta records the command snapshot");
        text.lines()
            .find_map(|line| line.strip_prefix("exit_code: "))
            .and_then(|code| code.trim().parse().ok())
            .expect("insta-cmd snapshots record the exit code")
    }

    fn config_args(config: &Path) -> (&Path, String) {
        let directory = config.parent().expect("case configuration has a directory");
        let file = config
            .file_name()
            .expect("case configuration has a name")
            .to_string_lossy()
            .into_owned();
        (directory, file)
    }
}

impl Interface for Cli<'_> {
    fn kind(&self) -> InterfaceKind {
        InterfaceKind::Cli
    }

    fn render(
        &self,
        config: &Path,
        environment: &Environment,
        snapshot: Option<&str>,
    ) -> Result<(), String> {
        let (directory, file) = Self::config_args(config);
        let command = Self::command(directory, &["render", "--config", &file], environment);
        let code = match snapshot {
            Some(name) => self.snapshot(command, name),
            None => {
                let mut command = command;
                let output = command.output().expect("dbmd should start");
                if !output.status.success() {
                    return Err(String::from_utf8_lossy(&output.stderr).into_owned());
                }
                0
            }
        };
        if code == 0 {
            Ok(())
        } else {
            Err(format!("dbmd render exited with status {code}"))
        }
    }

    fn verify(&self, config: &Path, environment: &Environment) -> Result<Freshness, String> {
        let (directory, file) = Self::config_args(config);
        let output = Self::command(
            directory,
            &["verify", "--config", &file, "--diff"],
            environment,
        )
        .output()
        .expect("dbmd should start");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if output.status.success() {
            return Ok(Freshness::Fresh);
        }
        if !stderr.starts_with(DRIFT_HEADER) {
            return Err(stderr);
        }
        let changes = stderr
            .lines()
            .skip_while(|line| *line != "Changed:")
            .skip(1)
            .take_while(|line| !line.is_empty())
            .map(|line| {
                let (kind, path) = line
                    .trim_start()
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| format!("unparseable drift line `{line}`"))?;
                let kind = match kind {
                    "added" => ChangeKind::Added,
                    "modified" => ChangeKind::Modified,
                    "deleted" => ChangeKind::Deleted,
                    other => return Err(format!("unknown drift kind `{other}`")),
                };
                Ok((path.trim_start().to_owned(), kind))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Freshness::Drifted {
            changes,
            diff: Some(stderr),
        })
    }

    fn destination(&self, config: &Path, environment: &Environment) -> Result<PathBuf, String> {
        destination(config, environment)
    }

    fn command(
        &self,
        project_root: &Path,
        args: &[String],
        environment: &Environment,
        snapshot: &str,
    ) -> Result<i32, String> {
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(self.snapshot(Self::command(project_root, &args, environment), snapshot))
    }
}

#[rstest]
fn case(#[files("tests/cases/**/case.toml")] manifest: PathBuf) {
    let case = Case::load(&manifest, &cases_root()).unwrap_or_else(|error| panic!("{error:#}"));
    let result = match case.interface {
        InterfaceKind::Library => run_case(&case, &Library),
        InterfaceKind::Cli => run_case(
            &case,
            &Cli {
                case_root: &case.root,
            },
        ),
    };
    result.unwrap_or_else(|error| panic!("{error:#}"));
}

/// Every file belongs to one case, and the coverage matrix names exactly the
/// cases that exist, so the matrix cannot drift from the tree.
#[test]
fn coverage_matrix_names_every_case_and_only_existing_cases() {
    let root = cases_root();
    let cases = assert_case_tree(&root, &[COVERAGE])
        .unwrap_or_else(|error| panic!("{error:#}"))
        .into_iter()
        .collect::<BTreeSet<_>>();
    let matrix = fs::read_to_string(root.join(COVERAGE)).expect("coverage matrix exists");
    let referenced = matrix
        .split("](")
        .skip(1)
        .filter_map(|link| link.split_once(')').map(|(target, _)| target))
        .filter_map(|target| target.strip_suffix("/case.toml"))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();

    let unknown = referenced.difference(&cases).collect::<Vec<_>>();
    let unlisted = cases.difference(&referenced).collect::<Vec<_>>();
    assert!(
        unknown.is_empty() && unlisted.is_empty(),
        "{COVERAGE} is out of date\n  names missing cases: {unknown:?}\n  omits cases: {unlisted:?}"
    );
}
