//! The shared case lifecycle and the interface it drives.

use std::{
    collections::BTreeMap,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, ensure, Context, Result};

use super::{
    golden::{Normalizer, UpdateMode},
    model::{Case, Expectation, Goldens, InterfaceKind, Run, CASE_MANIFEST},
    project::CaseProject,
    tree::ArtifactTree,
};

const DRIFT_PROBE: &[u8] = b"\ndbmd case drift probe\n";

/// Process-level observations of one command execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    /// Exit status code.
    pub status: i32,
    /// Captured standard output.
    pub stdout: String,
    /// Captured standard error.
    pub stderr: String,
}

/// What an interface observed while rendering one configuration.
#[derive(Debug, Clone)]
pub struct Invocation {
    /// Written artifact path, or the diagnostic the interface reported.
    pub result: Result<PathBuf, String>,
    /// Status and streams when the interface is a process.
    pub transcript: Option<Transcript>,
}

/// How a canonical artifact entry differs from a fresh render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// The fresh render needs a path missing from the canonical artifact.
    Added,
    /// The path exists in both with different bytes.
    Modified,
    /// The canonical artifact holds a stale path.
    Deleted,
}

/// Result of verifying a canonical artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Freshness {
    /// The canonical artifact matches a fresh render.
    Fresh,
    /// Reported differences: artifact-relative path and kind.
    Drifted(Vec<(String, ChangeKind)>),
}

/// One product interface a case can run through.
pub trait Interface {
    /// Identifies the interface for the case's `interface` declaration.
    fn kind(&self) -> InterfaceKind;

    /// Renders `config` with exactly `environment`.
    fn render(&self, config: &Path, environment: &BTreeMap<String, String>) -> Invocation;

    /// Verifies the canonical artifact of `config` without modifying it.
    ///
    /// # Errors
    ///
    /// Returns the diagnostic when verification cannot complete.
    fn verify(
        &self,
        config: &Path,
        environment: &BTreeMap<String, String>,
    ) -> std::result::Result<Freshness, String>;
}

/// Runs every run of `case` through `interface` and checks or updates goldens.
///
/// # Errors
///
/// Returns an error naming the case and run for any unmet expectation,
/// including a structured diff and the accept command for golden mismatches.
pub fn run_case(case: &Case, interface: &dyn Interface, mode: UpdateMode) -> Result<()> {
    ensure!(
        interface.kind() == case.interface,
        "case `{}` declares interface `{}`, but this suite drives `{}`; move it to the `{}` case tree",
        case.name,
        case.interface,
        interface.kind(),
        case.interface
    );
    let project = CaseProject::materialize(case)?;
    let mut observed = ArtifactTree::default();
    for run in &case.runs {
        let lifecycle = Lifecycle {
            case,
            run,
            project: &project,
            interface,
            mode,
            normalizer: project.normalizer(),
        };
        match case.expect {
            Expectation::Artifact => lifecycle.succeed(&mut observed),
            Expectation::Error => lifecycle.fail(&mut observed),
        }
        .with_context(|| format!("case `{}` run `{}`", case.name, run.name))?;
    }
    if let Goldens::Expected(directory) = &case.goldens {
        settle_goldens(case, directory, &observed, mode)?;
    }
    Ok(())
}

struct Lifecycle<'a> {
    case: &'a Case,
    run: &'a Run,
    project: &'a CaseProject,
    interface: &'a dyn Interface,
    mode: UpdateMode,
    normalizer: Normalizer,
}

impl Lifecycle<'_> {
    fn config(&self) -> &Path {
        self.project.config(self.run)
    }

    fn render(&self) -> Invocation {
        self.interface
            .render(self.config(), self.project.environment())
    }

    fn verify(&self) -> Result<Freshness> {
        self.interface
            .verify(self.config(), self.project.environment())
            .map_err(|diagnostic| anyhow!("verify failed:\n{}", self.normalizer.apply(&diagnostic)))
    }

    fn succeed(&self, observed: &mut ArtifactTree) -> Result<()> {
        let first = self.render();
        let destination = self.rendered(&first)?;
        let is_file = destination.is_file();
        let relative = self.relative_destination(&destination)?;
        let artifact = ArtifactTree::read(&destination)?;
        ensure!(!artifact.is_empty(), "render produced an empty artifact");
        self.assert_no_leaks(&artifact)?;

        match &self.case.goldens {
            Goldens::Expected(_) => {
                let run = Path::new(&self.run.name);
                let prefix = if is_file {
                    relative
                        .parent()
                        .map_or_else(PathBuf::new, Path::to_path_buf)
                } else {
                    relative.clone()
                };
                observed.graft(&run.join("artifact").join(prefix), &artifact);
                self.record_transcript(observed, first.transcript.as_ref());
            }
            Goldens::InProject => self.settle_in_project(&relative, &artifact, is_file)?,
        }

        let freshness = self.verify()?;
        ensure!(
            freshness == Freshness::Fresh,
            "verify reported drift right after render: {freshness:?}"
        );

        let second = self.render();
        let repeated = self.rendered(&second)?;
        ensure!(
            ArtifactTree::read(&repeated)? == artifact,
            "a second render is not byte-identical"
        );
        ensure!(
            self.normalized(second.transcript.as_ref())
                == self.normalized(first.transcript.as_ref()),
            "a second render produced different status or output streams"
        );

        self.assert_drift_is_read_only(&destination, &artifact, is_file)
    }

    fn fail(&self, observed: &mut ArtifactTree) -> Result<()> {
        let before = ArtifactTree::read_dir_or_empty(self.project.root())?;
        let invocation = self.render();
        let diagnostic = match &invocation.result {
            Ok(path) => bail!(
                "render succeeded and wrote `{}`, but the case expects an error",
                self.normalizer.apply(&path.to_string_lossy())
            ),
            Err(diagnostic) => diagnostic,
        };
        if invocation.transcript.is_some() {
            self.record_transcript(observed, invocation.transcript.as_ref());
        } else {
            observed.insert(
                Path::new(&self.run.name).join("error.txt"),
                self.normalizer.apply(diagnostic),
            );
        }
        let changes = before.diff(&ArtifactTree::read_dir_or_empty(self.project.root())?);
        ensure!(
            changes.is_empty(),
            "the failed render changed the project:\n{}",
            changes.report()
        );
        Ok(())
    }

    fn rendered(&self, invocation: &Invocation) -> Result<PathBuf> {
        invocation
            .result
            .clone()
            .map_err(|diagnostic| anyhow!("render failed:\n{}", self.normalizer.apply(&diagnostic)))
    }

    fn relative_destination(&self, destination: &Path) -> Result<PathBuf> {
        let directory = self
            .config()
            .parent()
            .context("configuration has no parent")?;
        let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        canonical(destination)
            .strip_prefix(canonical(directory))
            .map(Path::to_path_buf)
            .map_err(|_| {
                anyhow!(
                    "artifact `{}` is outside the configuration directory",
                    self.normalizer.apply(&destination.to_string_lossy())
                )
            })
    }

    fn record_transcript(&self, observed: &mut ArtifactTree, transcript: Option<&Transcript>) {
        if let Some(transcript) = self.normalized(transcript) {
            let run = Path::new(&self.run.name);
            observed.insert(run.join("status.txt"), format!("{}\n", transcript.status));
            observed.insert(run.join("stdout.txt"), transcript.stdout);
            observed.insert(run.join("stderr.txt"), transcript.stderr);
        }
    }

    fn normalized(&self, transcript: Option<&Transcript>) -> Option<Transcript> {
        transcript.map(|transcript| Transcript {
            status: transcript.status,
            stdout: self.normalizer.apply(&transcript.stdout),
            stderr: self.normalizer.apply(&transcript.stderr),
        })
    }

    fn settle_in_project(
        &self,
        relative: &Path,
        artifact: &ArtifactTree,
        is_file: bool,
    ) -> Result<()> {
        let directory = self.run.config.parent().unwrap_or_else(|| Path::new(""));
        let golden_path = self.case.root.join(directory).join(relative);
        if self.mode == UpdateMode::Update {
            return artifact.write_artifact(&golden_path, is_file);
        }
        let golden = ArtifactTree::read(&golden_path).with_context(|| {
            format!(
                "committed artifact `{}` is missing; create it with `{}`",
                golden_path.display(),
                self.case.accept
            )
        })?;
        let diff = golden.diff(artifact);
        ensure!(
            diff.is_empty(),
            "rendered artifact differs from committed `{}`:\n{}\nIf the change is intended, accept it with `{}` and review the git diff.",
            golden_path.display(),
            diff.report(),
            self.case.accept
        );
        Ok(())
    }

    fn assert_no_leaks(&self, artifact: &ArtifactTree) -> Result<()> {
        let forbidden = self
            .normalizer
            .values()
            .map(str::to_owned)
            .chain(self.project.environment().values().cloned())
            .chain(self.case.forbidden.iter().cloned())
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>();
        for (path, bytes) in artifact.iter() {
            for value in &forbidden {
                ensure!(
                    !bytes
                        .windows(value.len())
                        .any(|window| window == value.as_bytes()),
                    "artifact file `{}` contains environment, temporary-path, or credential value `{}`",
                    path.display(),
                    self.normalizer.apply(value)
                );
            }
        }
        Ok(())
    }

    fn assert_drift_is_read_only(
        &self,
        destination: &Path,
        artifact: &ArtifactTree,
        is_file: bool,
    ) -> Result<()> {
        let edited = artifact
            .first()
            .context("artifact has no file to edit")?
            .to_path_buf();
        let edited_path = if is_file {
            destination.to_path_buf()
        } else {
            destination.join(&edited)
        };
        fs::OpenOptions::new()
            .append(true)
            .open(&edited_path)?
            .write_all(DRIFT_PROBE)?;
        let drifted = ArtifactTree::read(destination)?;

        let reported = self.verify()?;
        let expected = Freshness::Drifted(vec![(
            edited.to_string_lossy().replace('\\', "/"),
            ChangeKind::Modified,
        )]);
        ensure!(
            reported == expected,
            "after editing `{}`, verify reported {reported:?} instead of {expected:?}",
            edited.display()
        );
        ensure!(
            ArtifactTree::read(destination)? == drifted,
            "verify rewrote the drifted artifact"
        );

        let restored = self.render();
        self.rendered(&restored)?;
        ensure!(
            ArtifactTree::read(destination)? == *artifact,
            "rendering after drift did not restore the artifact"
        );
        ensure!(
            self.verify()? == Freshness::Fresh,
            "verify reported drift after the artifact was restored"
        );
        Ok(())
    }
}

fn settle_goldens(
    case: &Case,
    directory: &Path,
    observed: &ArtifactTree,
    mode: UpdateMode,
) -> Result<()> {
    let golden = ArtifactTree::read_dir_or_empty(directory)?;
    if mode == UpdateMode::Update {
        if golden != *observed {
            observed.write_dir(directory)?;
        }
        return Ok(());
    }
    let diff = golden.diff(observed);
    ensure!(
        diff.is_empty(),
        "case `{}` differs from its goldens in `{}`:\n{}\nIf the change is intended, accept it with `{}` and review the git diff.",
        case.name,
        directory.display(),
        diff.report(),
        case.accept
    );
    Ok(())
}

/// Requires every file under `cases_root` to belong to exactly one case
/// folder and at least one case to exist.
///
/// # Errors
///
/// Returns an error naming stray files and nested case folders.
pub fn assert_case_tree(cases_root: &Path) -> Result<()> {
    fn visit(
        directory: &Path,
        root: &Path,
        inside: bool,
        problems: &mut Vec<String>,
    ) -> Result<usize> {
        let is_case = directory.join(CASE_MANIFEST).is_file();
        if is_case && inside {
            problems.push(format!(
                "nested case `{}`",
                directory.strip_prefix(root)?.display()
            ));
        }
        let mut cases = usize::from(is_case);
        let mut entries = fs::read_dir(directory)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                cases += visit(&path, root, inside || is_case, problems)?;
            } else if !(inside || is_case) {
                problems.push(format!(
                    "`{}` is outside any case folder (a folder with `{CASE_MANIFEST}`)",
                    path.strip_prefix(root)?.display()
                ));
            }
        }
        Ok(cases)
    }

    let mut problems = Vec::new();
    let cases = visit(cases_root, cases_root, false, &mut problems)?;
    ensure!(cases > 0, "`{}` holds no cases", cases_root.display());
    ensure!(
        problems.is_empty(),
        "case tree `{}` is malformed:\n  {}",
        cases_root.display(),
        problems.join("\n  ")
    );
    Ok(())
}
