//! Isolated temporary projects materialized from committed cases.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};

use super::model::{Backend, Case, Run, CASE_MANIFEST};
use crate::TestProject;

/// A case copied into a temporary project with its databases created.
pub struct CaseProject {
    project: TestProject,
    configs: BTreeMap<String, PathBuf>,
}

impl CaseProject {
    /// Copies the case inputs (never its manifest or snapshots), writes each
    /// run's configuration, and creates embedded databases from their schemas.
    ///
    /// # Errors
    ///
    /// Returns an error naming the case when an input cannot be copied, a run
    /// configuration cannot be derived, or a schema fails to execute.
    pub fn materialize(case: &Case) -> Result<Self> {
        let project = TestProject::new();
        copy_inputs(&case.root, project.root())
            .with_context(|| format!("case `{}`: failed to copy inputs", case.name))?;
        let mut configs = BTreeMap::new();
        for run in &case.runs {
            let config = derive_config(project.root(), run)
                .with_context(|| format!("case `{}` run `{}`", case.name, run.name))?;
            configs.insert(run.name.clone(), config);
        }
        let materialized = Self { project, configs };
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

    fn create_databases(&self, case: &Case) -> Result<()> {
        let mut created = BTreeSet::new();
        for source in case
            .sources
            .iter()
            .filter(|source| source.backend.is_embedded())
        {
            let paths = match &source.path {
                Some(path) => vec![self.root().join(path)],
                None => self.configured_paths(case, &source.id)?,
            };
            ensure!(
                !paths.is_empty(),
                "source `{}` has no `path` and no configuration defines it",
                source.id
            );
            for path in paths {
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
        }
        Ok(())
    }

    fn configured_paths(&self, case: &Case, id: &str) -> Result<Vec<PathBuf>> {
        let mut configs = self.configs.values().cloned().collect::<BTreeSet<_>>();
        if configs.is_empty() {
            configs.insert(self.root().join("dbmd.toml"));
        }
        let mut paths = Vec::new();
        for config in configs.iter().filter(|config| config.is_file()) {
            if let Some(path) = configured_source_path(config, id)
                .with_context(|| format!("case `{}`", case.name))?
            {
                paths.push(path);
            }
        }
        Ok(paths)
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
    let Ok(table) = parse_table(config) else {
        // Malformed configurations are inputs of error cases; they define no
        // databases to create.
        return Ok(None);
    };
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
        bail!(
            "embedded source `{id}` must use a literal path or a `[[source]] path`, found `{path}`"
        );
    }
    let directory = config.parent().context("configuration has no parent")?;
    Ok(Some(directory.join(path)))
}

fn parse_table(path: &Path) -> Result<toml::Table> {
    toml::from_str(&fs::read_to_string(path)?)
        .with_context(|| format!("failed to parse `{}`", path.display()))
}

/// Reads ordered `.sql` files from `path`.
pub(super) fn read_sql_directory(path: &Path) -> Result<String> {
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

/// Reports whether a case-folder path is harness-owned rather than an input.
pub(super) fn is_harness_file(relative: &Path) -> bool {
    let snapshot = relative.parent() == Some(Path::new(""))
        && relative
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.ends_with(".snap") || name.ends_with(".snap.new"));
    relative == Path::new(CASE_MANIFEST) || snapshot
}

fn copy_inputs(root: &Path, destination: &Path) -> Result<()> {
    fn visit(root: &Path, current: &Path, destination: &Path) -> Result<()> {
        for entry in fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            let relative = path.strip_prefix(root)?;
            if is_harness_file(relative) {
                continue;
            }
            let kind = entry.file_type()?;
            ensure!(
                !kind.is_symlink(),
                "case input `{}` is a symbolic link",
                path.display()
            );
            let target = destination.join(relative);
            if kind.is_dir() {
                fs::create_dir_all(&target)?;
                visit(root, &path, destination)?;
            } else {
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }
    visit(root, root, destination)
}
