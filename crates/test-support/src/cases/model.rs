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
    /// Case-relative database path; defaults to `sources.<id>.path` of every
    /// configuration that defines it.
    #[serde(default)]
    pub path: Option<PathBuf>,
}

/// The outcome every render run of a case must produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expectation {
    /// Rendering succeeds and produces the snapshotted artifact.
    Artifact,
    /// Rendering fails with the snapshotted diagnostic and changes nothing.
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

/// One render of one configuration through the full artifact lifecycle.
#[derive(Debug, Clone)]
pub struct Run {
    /// Stable name; prefixes the run's snapshot names.
    pub name: String,
    /// Case-relative configuration this run starts from.
    pub config: PathBuf,
    /// Replacement `[artifact]` table, or `None` to render `config` unchanged.
    pub artifact: Option<toml::Table>,
}

/// One command-line invocation whose transcript and filesystem effects are
/// snapshotted. Commands run from the project root after every render run.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    /// Stable name; prefixes the command's snapshot names.
    pub name: String,
    /// Arguments after the program name.
    pub args: Vec<String>,
    /// Exit status the command must return.
    pub status: i32,
}

/// One fully described case.
#[derive(Debug, Clone)]
pub struct Case {
    /// Human-readable identity used in every failure.
    pub name: String,
    /// One-sentence behavior; recorded as each snapshot's description.
    pub summary: String,
    /// Committed project tree that is copied, never written by a run.
    pub root: PathBuf,
    /// Interface the case runs through.
    pub interface: InterfaceKind,
    /// Outcome required of every render run.
    pub expect: Option<Expectation>,
    /// Sources whose databases the case provides.
    pub sources: Vec<CaseSource>,
    /// Literal environment passed to every operation.
    pub environment: BTreeMap<String, String>,
    /// Render runs, in order.
    pub runs: Vec<Run>,
    /// Command-line invocations, in order, after the render runs.
    pub commands: Vec<Command>,
    /// Literal values that must never appear in an artifact.
    pub forbidden: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    summary: String,
    interface: InterfaceKind,
    #[serde(default)]
    expect: Option<Expectation>,
    #[serde(default)]
    config: Option<PathBuf>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    source: Vec<CaseSource>,
    #[serde(default)]
    artifact: Vec<ArtifactEntry>,
    #[serde(default)]
    command: Vec<Command>,
}

#[derive(Debug, Deserialize)]
struct ArtifactEntry {
    name: String,
    #[serde(flatten)]
    table: toml::Table,
}

impl Case {
    /// Loads the case whose `case.toml` is `manifest`; `cases_root` names it.
    ///
    /// # Errors
    ///
    /// Returns an error naming the case for unknown keys, unsafe paths,
    /// duplicate names, a missing configuration, or an expectation that does
    /// not match the declared runs.
    pub fn load(manifest: &Path, cases_root: &Path) -> Result<Self> {
        let root = manifest
            .parent()
            .context("case manifest has no parent directory")?
            .to_path_buf();
        let name = root
            .strip_prefix(cases_root)
            .unwrap_or(&root)
            .to_string_lossy()
            .replace('\\', "/");
        let parsed = fs::read_to_string(manifest)
            .with_context(|| format!("case `{name}`: failed to read `{}`", manifest.display()))
            .and_then(|text| {
                toml::from_str::<Manifest>(&text)
                    .with_context(|| format!("case `{name}`: invalid `{CASE_MANIFEST}`"))
            })?;

        let config = parsed.config.unwrap_or_else(|| PathBuf::from("dbmd.toml"));
        let runs = if !parsed.artifact.is_empty() {
            parsed
                .artifact
                .into_iter()
                .map(|entry| Run {
                    name: entry.name,
                    config: config.clone(),
                    artifact: Some(entry.table),
                })
                .collect()
        } else if parsed.command.is_empty() {
            vec![Run {
                name: "default".into(),
                config: config.clone(),
                artifact: None,
            }]
        } else {
            Vec::new()
        };

        let case = Self {
            name,
            summary: parsed.summary,
            root,
            interface: parsed.interface,
            expect: parsed.expect,
            sources: parsed.source,
            environment: parsed.env,
            runs,
            commands: parsed.command,
            forbidden: Vec::new(),
        };
        case.validate()?;
        Ok(case)
    }

    /// Checks invariants shared by every way of building a case.
    ///
    /// # Errors
    ///
    /// Returns an error naming the case when a name, path, or expectation is
    /// ambiguous, unsafe, or inconsistent with the declared operations.
    pub fn validate(&self) -> Result<()> {
        self.validate_inner()
            .with_context(|| format!("case `{}`", self.name))
    }

    fn validate_inner(&self) -> Result<()> {
        ensure!(
            !self.summary.trim().is_empty(),
            "`summary` must describe the behavior"
        );
        ensure!(
            !self.runs.is_empty() || !self.commands.is_empty(),
            "declares neither render runs nor commands"
        );
        match (self.runs.is_empty(), self.expect) {
            (false, None) => bail!("render runs require `expect = \"artifact\"` or `\"error\"`"),
            (true, Some(_)) => bail!("`expect` applies only to render runs"),
            _ => {}
        }
        if !self.commands.is_empty() {
            ensure!(
                self.interface == InterfaceKind::Cli,
                "`[[command]]` requires `interface = \"cli\"`"
            );
        }
        let mut names = BTreeSet::new();
        for name in self
            .runs
            .iter()
            .map(|run| &run.name)
            .chain(self.commands.iter().map(|command| &command.name))
        {
            ensure!(
                !name.is_empty()
                    && !name.starts_with('.')
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
                "run or command name `{name}` must use letters, digits, `-`, or `_`"
            );
            ensure!(names.insert(name), "repeats run or command name `{name}`");
        }
        for run in &self.runs {
            ensure_relative(&run.config, "config")?;
            ensure!(
                self.root.join(&run.config).is_file(),
                "configuration `{}` does not exist",
                run.config.display()
            );
        }
        for command in &self.commands {
            ensure!(
                !command.args.is_empty(),
                "command `{}` has no arguments",
                command.name
            );
        }
        let mut sources = BTreeSet::new();
        for source in &self.sources {
            ensure!(!source.id.is_empty(), "has an empty source ID");
            ensure!(sources.insert(&source.id), "repeats source `{}`", source.id);
            ensure_relative(&source.schema_dir, "schema_dir")?;
            if let Some(path) = &source.path {
                ensure_relative(path, "source path")?;
            }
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
