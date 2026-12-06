//! The declarative case model and the `case.toml` schema.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;

/// File name that marks a directory as one case.
pub const CASE_MANIFEST: &str = "case.toml";

/// Directory, beside [`CASE_MANIFEST`], that holds a case's goldens.
pub(super) const EXPECTED_DIRECTORY: &str = "expected";

/// Database engines whose fixtures a case can name.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Clickhouse,
    Duckdb,
    Mariadb,
    Mysql,
    Postgres,
    Sqlite,
}

impl Backend {
    /// Returns the configuration spelling of this backend.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Clickhouse => "clickhouse",
            Self::Duckdb => "duckdb",
            Self::Mariadb => "mariadb",
            Self::Mysql => "mysql",
            Self::Postgres => "postgres",
            Self::Sqlite => "sqlite",
        }
    }

    /// Reports whether the harness creates this database from its schema.
    ///
    /// Server databases are provisioned by the caller, which supplies their
    /// endpoints through the case environment.
    #[must_use]
    pub const fn is_embedded(self) -> bool {
        matches!(self, Self::Duckdb | Self::Sqlite)
    }
}

/// One source whose database the case provides.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseSource {
    /// Source ID in the run configurations.
    pub id: String,
    /// Engine that executes the schema.
    pub backend: Backend,
    /// Case-relative directory of ordered `.sql` files.
    pub schema_dir: PathBuf,
}

/// The outcome every run of a case must produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expectation {
    /// Rendering succeeds and produces the golden artifact.
    Artifact,
    /// Rendering fails with the golden diagnostic and changes nothing.
    Error,
}

/// The product interface that drives a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceKind {
    /// The application library API.
    Library,
    /// The compiled `dbmd` command.
    Cli,
}

impl fmt::Display for InterfaceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Library => "library",
            Self::Cli => "cli",
        })
    }
}

/// One render of one configuration.
#[derive(Debug, Clone)]
pub struct Run {
    /// Stable name; also the golden directory under `expected/`.
    pub name: String,
    /// Case-relative configuration this run starts from.
    pub config: PathBuf,
    /// Replacement `[artifact]` table, or `None` to render `config` unchanged.
    pub artifact: Option<toml::Table>,
}

/// Where a case keeps its goldens.
#[derive(Debug, Clone)]
pub enum Goldens {
    /// `expected/<run>/` beside the manifest: the artifact tree under
    /// `artifact/`, plus `error.txt` or the command's `status.txt`,
    /// `stdout.txt`, and `stderr.txt`.
    Expected(PathBuf),
    /// The artifact committed in the project at its configured destination,
    /// as executable examples document it.
    InProject,
}

/// One fully described case.
#[derive(Debug, Clone)]
pub struct Case {
    /// Human-readable identity used in every failure.
    pub name: String,
    /// Committed project tree that is copied, never written in check mode.
    pub root: PathBuf,
    /// Case-relative paths that are not part of the project.
    pub excluded: Vec<PathBuf>,
    /// Interface the case must run through.
    pub interface: InterfaceKind,
    /// Outcome required of every run.
    pub expect: Expectation,
    /// Sources whose databases the case provides.
    pub sources: Vec<CaseSource>,
    /// Environment; `{project}` expands to the temporary project root.
    pub environment: BTreeMap<String, String>,
    /// Ordered runs.
    pub runs: Vec<Run>,
    /// Golden location.
    pub goldens: Goldens,
    /// Literal values that must never appear in an artifact.
    pub forbidden: Vec<String>,
    /// Command that accepts changed goldens.
    pub accept: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    summary: String,
    interface: InterfaceKind,
    expect: Expectation,
    #[serde(default = "default_config")]
    config: PathBuf,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    source: Vec<CaseSource>,
    #[serde(default)]
    artifact: Vec<ArtifactEntry>,
}

#[derive(Debug, Deserialize)]
struct ArtifactEntry {
    name: String,
    #[serde(flatten)]
    table: toml::Table,
}

fn default_config() -> PathBuf {
    PathBuf::from("dbmd.toml")
}

impl Case {
    /// Loads the case whose `case.toml` is `manifest`.
    ///
    /// `cases_root` names the case relative to its tree; `accept` is the
    /// command printed when goldens differ.
    ///
    /// # Errors
    ///
    /// Returns an error naming the case for unreadable or unknown keys,
    /// unsafe paths, duplicate names, or a missing configuration.
    pub fn load(manifest: &Path, cases_root: &Path, accept: &str) -> Result<Self> {
        let root = manifest
            .parent()
            .context("case manifest has no parent directory")?
            .to_path_buf();
        let name = root
            .strip_prefix(cases_root)
            .unwrap_or(&root)
            .to_string_lossy()
            .into_owned();
        let parsed = fs::read_to_string(manifest)
            .with_context(|| format!("case `{name}`: failed to read `{}`", manifest.display()))
            .and_then(|text| {
                toml::from_str::<Manifest>(&text)
                    .with_context(|| format!("case `{name}`: invalid `{CASE_MANIFEST}`"))
            })?;
        ensure!(
            !parsed.summary.trim().is_empty(),
            "case `{name}`: `summary` must describe the behavior"
        );
        ensure_relative(&parsed.config, "config").with_context(|| format!("case `{name}`"))?;
        ensure!(
            root.join(&parsed.config).is_file(),
            "case `{name}`: configuration `{}` does not exist",
            parsed.config.display()
        );

        let runs = if parsed.artifact.is_empty() {
            vec![Run {
                name: "default".into(),
                config: parsed.config.clone(),
                artifact: None,
            }]
        } else {
            parsed
                .artifact
                .into_iter()
                .map(|entry| Run {
                    name: entry.name,
                    config: parsed.config.clone(),
                    artifact: Some(entry.table),
                })
                .collect()
        };

        let case = Self {
            name,
            excluded: vec![
                PathBuf::from(CASE_MANIFEST),
                PathBuf::from(EXPECTED_DIRECTORY),
            ],
            goldens: Goldens::Expected(root.join(EXPECTED_DIRECTORY)),
            root,
            interface: parsed.interface,
            expect: parsed.expect,
            sources: parsed.source,
            environment: parsed.env,
            runs,
            forbidden: Vec::new(),
            accept: accept.to_owned(),
        };
        case.validate()?;
        Ok(case)
    }

    /// Checks invariants shared by every way of building a case.
    ///
    /// # Errors
    ///
    /// Returns an error naming the case when a run or source is ambiguous or
    /// unsafe, or when the golden location cannot hold the expected outcome.
    pub fn validate(&self) -> Result<()> {
        let name = &self.name;
        ensure!(!self.runs.is_empty(), "case `{name}` declares no runs");
        let mut runs = BTreeSet::new();
        for run in &self.runs {
            ensure!(
                !run.name.is_empty()
                    && run
                        .name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric()
                            || matches!(byte, b'-' | b'_' | b'.'))
                    && !run.name.starts_with('.'),
                "case `{name}`: run name `{}` must use letters, digits, `-`, `_`, or `.`",
                run.name
            );
            ensure!(
                runs.insert(&run.name),
                "case `{name}` repeats run `{}`",
                run.name
            );
            ensure_relative(&run.config, "config").with_context(|| format!("case `{name}`"))?;
        }
        let mut sources = BTreeSet::new();
        for source in &self.sources {
            ensure!(
                !source.id.is_empty(),
                "case `{name}` has an empty source ID"
            );
            ensure!(
                sources.insert(&source.id),
                "case `{name}` repeats source `{}`",
                source.id
            );
            ensure_relative(&source.schema_dir, "schema_dir")
                .with_context(|| format!("case `{name}` source `{}`", source.id))?;
        }
        if matches!(self.goldens, Goldens::InProject) {
            ensure!(
                self.expect == Expectation::Artifact && self.interface == InterfaceKind::Library,
                "case `{name}`: in-project goldens hold only library artifacts"
            );
        }
        Ok(())
    }
}

pub(super) fn ensure_relative(path: &Path, label: &str) -> Result<()> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        bail!(
            "{label} `{}` must be a non-empty relative path",
            path.display()
        );
    }
    ensure!(
        path.components()
            .all(|component| matches!(component, Component::Normal(_))),
        "{label} `{}` must not contain traversal or special components",
        path.display()
    );
    Ok(())
}
