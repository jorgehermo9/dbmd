//! Declarative command-line cases under `tests/cases/`, one test per folder.
//!
//! Cases here declare `interface = "cli"` and run through the compiled `dbmd`
//! binary with a cleared environment; their goldens include the exit status
//! and normalized output streams. Add a case with
//! `just case-new <name> cli` and accept goldens with `just cases-update`.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

use dbmd_app::{explain, ExplainDestination, ExplainRequest};
use dbmd_test_support::cases::{
    assert_case_tree, run_case, Case, ChangeKind, Freshness, Interface, InterfaceKind, Invocation,
    Transcript, UpdateMode,
};
use rstest::rstest;

const ACCEPT: &str = "just cases-update";
const DRIFT_HEADER: &str = "error: canonical artifact has drifted";

fn cases_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases")
}

/// Drives cases through the compiled binary.
struct Cli;

impl Cli {
    fn run(command: &str, config: &Path, environment: &BTreeMap<String, String>) -> Transcript {
        let directory = config.parent().expect("case configuration has a directory");
        let file = config.file_name().expect("case configuration has a name");
        let output = Command::new(env!("CARGO_BIN_EXE_dbmd"))
            .arg(command)
            .arg("--config")
            .arg(file)
            .current_dir(directory)
            .env_clear()
            .envs(environment)
            .output()
            .expect("dbmd binary should start");
        Transcript {
            status: output
                .status
                .code()
                .expect("dbmd should exit with a status code"),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// Asks the credential-free explain operation where the artifact lives.
    fn destination(
        config: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<PathBuf, String> {
        let report = explain(ExplainRequest::with_environment(
            config,
            environment.clone(),
        ))
        .map_err(|error| error.to_string())?;
        match report.destination {
            ExplainDestination::Filesystem { display_path, .. } => {
                Ok(if display_path.is_absolute() {
                    display_path
                } else {
                    config
                        .parent()
                        .expect("case configuration has a directory")
                        .join(display_path)
                })
            }
            ExplainDestination::Stdout => Err("artifact destination is standard output".into()),
        }
    }
}

impl Interface for Cli {
    fn kind(&self) -> InterfaceKind {
        InterfaceKind::Cli
    }

    fn render(&self, config: &Path, environment: &BTreeMap<String, String>) -> Invocation {
        let transcript = Self::run("render", config, environment);
        let result = if transcript.status == 0 {
            Self::destination(config, environment)
        } else {
            Err(transcript.stderr.clone())
        };
        Invocation {
            result,
            transcript: Some(transcript),
        }
    }

    fn verify(
        &self,
        config: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<Freshness, String> {
        let transcript = Self::run("verify", config, environment);
        if transcript.status == 0 {
            return Ok(Freshness::Fresh);
        }
        if !transcript.stderr.starts_with(DRIFT_HEADER) {
            return Err(transcript.stderr);
        }
        let changes = transcript
            .stderr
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
        Ok(Freshness::Drifted(changes))
    }
}

#[rstest]
fn case(#[files("tests/cases/**/case.toml")] manifest: PathBuf) {
    let case =
        Case::load(&manifest, &cases_root(), ACCEPT).unwrap_or_else(|error| panic!("{error:#}"));
    run_case(&case, &Cli, UpdateMode::from_env("DBMD_CASES_UPDATE"))
        .unwrap_or_else(|error| panic!("{error:#}"));
}

#[test]
fn every_file_belongs_to_exactly_one_case() {
    assert_case_tree(&cases_root()).unwrap_or_else(|error| panic!("{error:#}"));
}
