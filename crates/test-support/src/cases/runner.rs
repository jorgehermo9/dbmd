//! The shared case lifecycle, the interface it drives, and the dbmd-specific
//! artifact checks shared with executable examples.

use std::{
    collections::BTreeMap,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{anyhow, bail, ensure, Context, Result};

use super::{
    model::{Case, Expectation, InterfaceKind, Run, CASE_MANIFEST},
    project::{is_harness_file, CaseProject},
    redact::Redactions,
};
use crate::tree::ArtifactTree;

const DRIFT_PROBE: &[u8] = b"\ndbmd case drift probe\n";

/// Environment passed to every operation.
pub type Environment = BTreeMap<String, String>;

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
    /// Reported differences and, when available, dbmd's unified diff.
    Drifted {
        /// Artifact-relative path and kind of each difference.
        changes: Vec<(String, ChangeKind)>,
        /// Complete unified diff.
        diff: Option<String>,
    },
}

/// One product interface a case can run through.
pub trait Interface {
    /// Identifies the interface for the case's `interface` declaration.
    fn kind(&self) -> InterfaceKind;

    /// Renders `config`. A process interface records its transcript as the
    /// insta snapshot `snapshot` when one is named.
    ///
    /// # Errors
    ///
    /// Returns the diagnostic the interface reported.
    fn render(
        &self,
        config: &Path,
        environment: &Environment,
        snapshot: Option<&str>,
    ) -> std::result::Result<(), String>;

    /// Verifies the canonical artifact of `config` without modifying it.
    ///
    /// # Errors
    ///
    /// Returns the diagnostic when verification cannot complete.
    fn verify(
        &self,
        config: &Path,
        environment: &Environment,
    ) -> std::result::Result<Freshness, String>;

    /// Resolves where `config` writes its artifact.
    ///
    /// # Errors
    ///
    /// Returns the diagnostic when the destination cannot be resolved.
    fn destination(
        &self,
        config: &Path,
        environment: &Environment,
    ) -> std::result::Result<PathBuf, String>;

    /// Runs one command line from `project_root`, recording its transcript as
    /// the insta snapshot `snapshot`, and returns its exit status.
    ///
    /// # Errors
    ///
    /// Returns an error when the interface cannot run commands.
    fn command(
        &self,
        project_root: &Path,
        args: &[String],
        environment: &Environment,
        snapshot: &str,
    ) -> std::result::Result<i32, String> {
        let _ = (project_root, args, environment, snapshot);
        Err(format!(
            "the {} interface does not run commands",
            self.kind()
        ))
    }
}

/// Runs `case` through `interface`, asserting every observation as an insta
/// snapshot stored beside the case's `case.toml`.
///
/// # Errors
///
/// Returns an error naming the case for every unmet dbmd-specific check.
/// Snapshot mismatches fail through insta.
pub fn run_case(case: &Case, interface: &dyn Interface) -> Result<()> {
    ensure!(
        interface.kind() == case.interface,
        "case `{}` declares interface `{}`, but this suite drives `{}`",
        case.name,
        case.interface,
        interface.kind()
    );
    let project = CaseProject::materialize(case)?;
    let redactions = Redactions::new(project.root(), &case.environment);
    let mut settings = redactions.settings();
    settings.set_snapshot_path(&case.root);
    settings.set_prepend_module_to_snapshot(false);
    settings.set_omit_expression(true);
    settings.set_description(&case.summary);
    settings.set_input_file(case.root.join(CASE_MANIFEST));
    settings.bind(|| {
        let context = CaseRun {
            case,
            project: &project,
            interface,
            redactions: &redactions,
        };
        for run in &case.runs {
            match case.expect {
                Some(Expectation::Artifact) => context.succeed(run),
                Some(Expectation::Error) => context.fail(run),
                None => unreachable!("validated: render runs declare an expectation"),
            }
            .with_context(|| format!("case `{}` run `{}`", case.name, run.name))?;
        }
        for command in &case.commands {
            context
                .command(&command.name, &command.args, command.status)
                .with_context(|| format!("case `{}` command `{}`", case.name, command.name))?;
        }
        Ok(())
    })
}

/// Checks the canonical artifact of `config` that is already on disk:
/// verification is fresh, a second render is byte-identical, nothing leaks,
/// and an edited output file is reported as drift without being rewritten.
///
/// # Errors
///
/// Returns an error for the first unmet check.
pub fn check_artifact(
    interface: &dyn Interface,
    config: &Path,
    environment: &Environment,
    redactions: &Redactions,
    forbidden: &[String],
) -> Result<ArtifactTree> {
    let checks = Checks {
        interface,
        config,
        environment,
        redactions,
    };
    let destination = checks.destination()?;
    let is_file = destination.is_file();
    let artifact = ArtifactTree::read(&destination).with_context(|| {
        format!(
            "artifact `{}` cannot be read",
            redactions.apply(&destination.to_string_lossy())
        )
    })?;
    ensure!(!artifact.is_empty(), "the artifact is empty");

    checks.require_fresh("the canonical artifact")?;
    checks.render()?;
    ensure!(
        ArtifactTree::read(&destination)? == artifact,
        "a second render is not byte-identical"
    );
    assert_no_leaks(&artifact, redactions, forbidden)?;
    checks.assert_drift_is_read_only(&destination, &artifact, is_file)?;
    Ok(artifact)
}

struct Checks<'a> {
    interface: &'a dyn Interface,
    config: &'a Path,
    environment: &'a Environment,
    redactions: &'a Redactions,
}

impl Checks<'_> {
    fn destination(&self) -> Result<PathBuf> {
        self.interface
            .destination(self.config, self.environment)
            .map_err(|diagnostic| {
                anyhow!(
                    "destination cannot be resolved:\n{}",
                    self.redactions.apply(&diagnostic)
                )
            })
    }

    fn render(&self) -> Result<()> {
        self.interface
            .render(self.config, self.environment, None)
            .map_err(|diagnostic| anyhow!("render failed:\n{}", self.redactions.apply(&diagnostic)))
    }

    fn verify(&self) -> Result<Freshness> {
        self.interface
            .verify(self.config, self.environment)
            .map_err(|diagnostic| anyhow!("verify failed:\n{}", self.redactions.apply(&diagnostic)))
    }

    fn require_fresh(&self, subject: &str) -> Result<()> {
        match self.verify()? {
            Freshness::Fresh => Ok(()),
            Freshness::Drifted { changes, diff } => bail!(
                "{subject} is not fresh: {changes:?}\n{}",
                self.redactions.apply(diff.as_deref().unwrap_or_default())
            ),
        }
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

        let expected = vec![(
            edited.to_string_lossy().replace('\\', "/"),
            ChangeKind::Modified,
        )];
        match self.verify()? {
            Freshness::Drifted { changes, .. } if changes == expected => {}
            other => bail!(
                "after editing `{}`, verify reported {other:?} instead of {expected:?}",
                edited.display()
            ),
        }
        ensure!(
            ArtifactTree::read(destination)? == drifted,
            "verify rewrote the drifted artifact"
        );

        self.render()?;
        ensure!(
            ArtifactTree::read(destination)? == *artifact,
            "rendering after drift did not restore the artifact"
        );
        self.require_fresh("the restored artifact")
    }
}

fn assert_no_leaks(
    artifact: &ArtifactTree,
    redactions: &Redactions,
    forbidden: &[String],
) -> Result<()> {
    let values = redactions
        .values()
        .chain(forbidden.iter().map(String::as_str))
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();
    for (path, bytes) in artifact.iter() {
        for value in &values {
            ensure!(
                !bytes
                    .windows(value.len())
                    .any(|window| window == value.as_bytes()),
                "artifact file `{}` contains an environment, temporary-path, or credential value: `{}`",
                path.display(),
                redactions.apply(value)
            );
        }
    }
    Ok(())
}

struct CaseRun<'a> {
    case: &'a Case,
    project: &'a CaseProject,
    interface: &'a dyn Interface,
    redactions: &'a Redactions,
}

impl CaseRun<'_> {
    fn environment(&self) -> &Environment {
        &self.case.environment
    }

    fn succeed(&self, run: &Run) -> Result<()> {
        let config = self.project.config(run);
        self.interface
            .render(
                config,
                self.environment(),
                Some(&format!("{}.render", run.name)),
            )
            .map_err(|diagnostic| {
                anyhow!("render failed:\n{}", self.redactions.apply(&diagnostic))
            })?;
        let artifact = check_artifact(
            self.interface,
            config,
            self.environment(),
            self.redactions,
            &self.case.forbidden,
        )?;
        insta::assert_snapshot!(format!("{}.artifact", run.name), artifact.to_snapshot());
        Ok(())
    }

    fn fail(&self, run: &Run) -> Result<()> {
        let before = self.project_tree()?;
        let result = self.interface.render(
            self.project.config(run),
            self.environment(),
            Some(&format!("{}.render", run.name)),
        );
        let Err(diagnostic) = result else {
            bail!("render succeeded, but the case expects an error");
        };
        if self.interface.kind() == InterfaceKind::Library {
            insta::assert_snapshot!(format!("{}.error", run.name), diagnostic);
        }
        let after = self.project_tree()?;
        ensure!(
            before == after,
            "the failed render changed the project:\n{}",
            ArtifactTree::effects(&before, &after)
        );
        Ok(())
    }

    fn command(&self, name: &str, args: &[String], status: i32) -> Result<()> {
        let before = self.project_tree()?;
        let actual = self
            .interface
            .command(
                self.project.root(),
                args,
                self.environment(),
                &format!("{name}.cli"),
            )
            .map_err(|diagnostic| anyhow!(diagnostic))?;
        ensure!(
            actual == status,
            "exited with status {actual}, but the case declares `status = {status}`"
        );
        let mut after = self.project_tree()?;
        after.retain(|path| !is_harness_file(path));
        insta::assert_snapshot!(
            format!("{name}.effects"),
            ArtifactTree::effects(&before, &after)
        );
        Ok(())
    }

    fn project_tree(&self) -> Result<ArtifactTree> {
        Ok(ArtifactTree::read_dir_or_empty(self.project.root())?)
    }
}

/// Requires every file under `cases_root` to belong to exactly one case
/// folder, except the root-level files named in `root_files`, and at least one
/// case to exist.
///
/// # Errors
///
/// Returns an error naming stray files and nested case folders.
pub fn assert_case_tree(cases_root: &Path, root_files: &[&str]) -> Result<Vec<String>> {
    fn visit(
        directory: &Path,
        root: &Path,
        inside: bool,
        root_files: &[&str],
        cases: &mut Vec<String>,
        problems: &mut Vec<String>,
    ) -> Result<()> {
        let is_case = directory.join(CASE_MANIFEST).is_file();
        let relative = directory
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        if is_case {
            if inside {
                problems.push(format!("nested case `{relative}`"));
            }
            cases.push(relative);
        }
        let mut entries = fs::read_dir(directory)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                visit(&path, root, inside || is_case, root_files, cases, problems)?;
            } else if !(inside || is_case) {
                let file = path
                    .strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/");
                if !root_files.contains(&file.as_str()) {
                    problems.push(format!(
                        "`{file}` is outside any case folder (a folder with `{CASE_MANIFEST}`)"
                    ));
                }
            }
        }
        Ok(())
    }

    let mut cases = Vec::new();
    let mut problems = Vec::new();
    visit(
        cases_root,
        cases_root,
        false,
        root_files,
        &mut cases,
        &mut problems,
    )?;
    ensure!(
        !cases.is_empty(),
        "`{}` holds no cases",
        cases_root.display()
    );
    ensure!(
        problems.is_empty(),
        "case tree `{}` is malformed:\n  {}",
        cases_root.display(),
        problems.join("\n  ")
    );
    Ok(cases)
}
