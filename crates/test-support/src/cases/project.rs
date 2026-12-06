//! Isolated temporary projects materialized from committed cases.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};

use super::{
    golden::Normalizer,
    model::{Backend, Case, Run},
};
use crate::TestProject;

/// A case copied into a temporary project with its databases created.
pub struct CaseProject {
    project: TestProject,
    configs: BTreeMap<String, PathBuf>,
    environment: BTreeMap<String, String>,
}

impl CaseProject {
    /// Copies the case, writes each run's configuration, expands the
    /// environment, and creates embedded databases from their schemas.
    ///
    /// # Errors
    ///
    /// Returns an error naming the case when an input cannot be copied, a run
    /// configuration cannot be derived, or a schema fails to execute.
    pub fn materialize(case: &Case) -> Result<Self> {
        let project = TestProject::new();
        copy_tree(&case.root, project.root(), &case.root, &case.excluded)
            .with_context(|| format!("case `{}`: failed to copy inputs", case.name))?;
        let root = project.root().to_string_lossy().into_owned();
        let environment = case
            .environment
            .iter()
            .map(|(name, value)| (name.clone(), value.replace("{project}", &root)))
            .collect();

        let mut configs = BTreeMap::new();
        for run in &case.runs {
            let config = derive_config(project.root(), run)
                .with_context(|| format!("case `{}` run `{}`", case.name, run.name))?;
            configs.insert(run.name.clone(), config);
        }
        let materialized = Self {
            project,
            configs,
            environment,
        };
        materialized
            .create_databases(case)
            .with_context(|| format!("case `{}`: failed to create databases", case.name))?;
        Ok(materialized)
    }

    /// Returns the temporary project root.
    #[must_use]
    pub fn root(&self) -> &Path {
        self.project.root()
    }

    /// Returns the absolute configuration a run renders.
    ///
    /// # Panics
    ///
    /// Panics when `run` does not belong to the materialized case.
    #[must_use]
    pub fn config(&self, run: &Run) -> &Path {
        &self.configs[&run.name]
    }

    /// Returns the expanded case environment.
    #[must_use]
    pub fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    /// Returns the normalizer that hides this project's temporary root.
    #[must_use]
    pub fn normalizer(&self) -> Normalizer {
        Normalizer::for_project(self.root())
    }

    fn create_databases(&self, case: &Case) -> Result<()> {
        let embedded = case
            .sources
            .iter()
            .filter(|source| source.backend.is_embedded())
            .collect::<Vec<_>>();
        if embedded.is_empty() {
            return Ok(());
        }
        let mut created = BTreeSet::new();
        for source in embedded {
            let mut configured = false;
            for config in self.configs.values().collect::<BTreeSet<_>>() {
                let Some(path) = configured_source_path(config, &source.id)? else {
                    continue;
                };
                configured = true;
                if !created.insert(path.clone()) {
                    continue;
                }
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let sql = read_sql_directory(&self.root().join(&source.schema_dir))?;
                match source.backend {
                    Backend::Sqlite => rusqlite::Connection::open(&path)?.execute_batch(&sql)?,
                    Backend::Duckdb => duckdb::Connection::open(&path)?.execute_batch(&sql)?,
                    _ => unreachable!("only embedded sources are created by the harness"),
                }
            }
            ensure!(
                configured,
                "source `{}` is declared but no run configuration defines its path",
                source.id
            );
        }
        Ok(())
    }
}

/// Writes the configuration a run renders, beside the configuration it
/// starts from so relative paths resolve identically.
fn derive_config(project_root: &Path, run: &Run) -> Result<PathBuf> {
    let base = project_root.join(&run.config);
    let Some(artifact) = &run.artifact else {
        return Ok(base);
    };
    let mut table = parse_table(&base)?;
    table.insert("artifact".into(), toml::Value::Table(artifact.clone()));
    let stem = base
        .file_stem()
        .and_then(OsStr::to_str)
        .context("configuration has no UTF-8 file stem")?;
    let derived = base.with_file_name(format!("{stem}.{}.toml", run.name));
    ensure!(
        !derived.exists(),
        "derived configuration `{}` would overwrite a case input",
        derived.display()
    );
    fs::write(&derived, toml::to_string(&table)?)?;
    Ok(derived)
}

fn configured_source_path(config: &Path, id: &str) -> Result<Option<PathBuf>> {
    let table = parse_table(config)?;
    let Some(path) = table
        .get("sources")
        .and_then(toml::Value::as_table)
        .and_then(|sources| sources.get(id))
        .and_then(toml::Value::as_table)
        .and_then(|source| source.get("path"))
        .and_then(toml::Value::as_str)
    else {
        return Ok(None);
    };
    if path.contains("${") {
        bail!("embedded source `{id}` must use a literal path, found `{path}`");
    }
    let directory = config.parent().context("configuration has no parent")?;
    Ok(Some(directory.join(path)))
}

fn parse_table(path: &Path) -> Result<toml::Table> {
    toml::from_str(&fs::read_to_string(path)?)
        .with_context(|| format!("failed to parse `{}`", path.display()))
}

/// Reads ordered `.sql` files from `path`.
///
/// # Errors
///
/// Returns an error when the directory or a file cannot be read.
pub(crate) fn read_sql_directory(path: &Path) -> Result<String> {
    let mut files = fs::read_dir(path)
        .with_context(|| format!("schema directory `{}`", path.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|path| path.is_file() && path.extension() == Some(OsStr::new("sql")));
    files.sort();
    ensure!(
        !files.is_empty(),
        "schema directory `{}` has no SQL files",
        path.display()
    );
    let mut sql = String::new();
    for file in files {
        sql.push_str(&fs::read_to_string(&file)?);
        sql.push('\n');
    }
    Ok(sql)
}

fn copy_tree(source: &Path, destination: &Path, root: &Path, excluded: &[PathBuf]) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let path = entry.path();
        if excluded.iter().any(|excluded| {
            path.strip_prefix(root)
                .is_ok_and(|relative| relative == excluded)
        }) {
            continue;
        }
        let target = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        ensure!(
            !kind.is_symlink(),
            "case input `{}` is a symbolic link",
            path.display()
        );
        if kind.is_dir() {
            fs::create_dir_all(&target)?;
            copy_tree(&path, &target, root, excluded)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}
