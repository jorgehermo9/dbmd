//! Byte-exact file trees and the structured diff reported on mismatch.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{ensure, Context, Result};
use similar::TextDiff;

const DIFF_LINES_PER_FILE: usize = 40;

/// A set of files keyed by relative path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtifactTree {
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl ArtifactTree {
    /// Reads a file or directory; keys are relative to `path` itself, so a
    /// single file is keyed by its own name.
    ///
    /// # Errors
    ///
    /// Returns an error when `path` is missing, unreadable, or a symlink.
    pub fn read(path: &Path) -> Result<Self> {
        let mut tree = Self::default();
        if path.is_file() {
            let name = path.file_name().context("artifact file has no name")?;
            tree.files.insert(PathBuf::from(name), fs::read(path)?);
        } else {
            ensure!(path.is_dir(), "`{}` does not exist", path.display());
            tree.visit(path, path)?;
        }
        Ok(tree)
    }

    /// Reads a directory's contents, or an empty tree when it is absent.
    ///
    /// # Errors
    ///
    /// Returns an error when an entry cannot be read.
    pub fn read_dir_or_empty(path: &Path) -> Result<Self> {
        let mut tree = Self::default();
        if path.is_dir() {
            tree.visit(path, path)?;
        }
        Ok(tree)
    }

    fn visit(&mut self, root: &Path, current: &Path) -> Result<()> {
        let mut entries = fs::read_dir(current)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let kind = entry.file_type()?;
            ensure!(
                !kind.is_symlink(),
                "`{}` is a symbolic link; case trees hold regular files only",
                path.display()
            );
            if kind.is_dir() {
                self.visit(root, &path)?;
            } else {
                self.files
                    .insert(path.strip_prefix(root)?.to_path_buf(), fs::read(&path)?);
            }
        }
        Ok(())
    }

    /// Adds every file of `other` below `prefix`.
    pub fn graft(&mut self, prefix: &Path, other: &Self) {
        for (path, bytes) in &other.files {
            self.files.insert(prefix.join(path), bytes.clone());
        }
    }

    /// Adds one file.
    pub fn insert(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.into(), bytes.into());
    }

    /// Iterates files in path order.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, &[u8])> {
        self.files
            .iter()
            .map(|(path, bytes)| (path.as_path(), bytes.as_slice()))
    }

    /// Returns the first file in path order.
    #[must_use]
    pub fn first(&self) -> Option<&Path> {
        self.files.keys().next().map(PathBuf::as_path)
    }

    /// Reports whether the tree has no files.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Replaces the directory `destination` with exactly this tree.
    ///
    /// # Errors
    ///
    /// Returns an error when the old tree cannot be removed or a file cannot
    /// be written.
    pub fn write_dir(&self, destination: &Path) -> Result<()> {
        if destination.is_dir() {
            fs::remove_dir_all(destination)?;
        } else if destination.exists() {
            fs::remove_file(destination)?;
        }
        fs::create_dir_all(destination)?;
        for (path, bytes) in &self.files {
            let target = destination.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&target, bytes)?;
        }
        Ok(())
    }

    /// Replaces the artifact at `destination` with this tree, which was read
    /// from an artifact of the same shape by [`ArtifactTree::read`].
    ///
    /// # Errors
    ///
    /// Returns an error when the destination cannot be replaced.
    pub fn write_artifact(&self, destination: &Path, is_file: bool) -> Result<()> {
        if !is_file {
            return self.write_dir(destination);
        }
        let (_, bytes) = self
            .iter()
            .next()
            .context("a file artifact holds exactly one file")?;
        if destination.is_dir() {
            fs::remove_dir_all(destination)?;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(destination, bytes)?;
        Ok(())
    }

    /// Compares `self` (the golden) with `actual`.
    #[must_use]
    pub fn diff(&self, actual: &Self) -> TreeDiff {
        let mut diff = TreeDiff::default();
        for (path, expected) in &self.files {
            match actual.files.get(path) {
                None => diff.missing.push(path.clone()),
                Some(bytes) if bytes != expected => {
                    diff.changed
                        .push((path.clone(), expected.clone(), bytes.clone()));
                }
                Some(_) => {}
            }
        }
        diff.added = actual
            .files
            .keys()
            .filter(|path| !self.files.contains_key(*path))
            .cloned()
            .collect();
        diff
    }
}

/// Differences between a golden tree and an observed tree.
#[derive(Debug, Default)]
pub struct TreeDiff {
    /// Golden files the run did not produce.
    pub missing: Vec<PathBuf>,
    /// Produced files without a golden.
    pub added: Vec<PathBuf>,
    /// Files whose bytes differ: path, golden bytes, produced bytes.
    pub changed: Vec<(PathBuf, Vec<u8>, Vec<u8>)>,
}

impl TreeDiff {
    /// Reports whether the trees are identical.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.added.is_empty() && self.changed.is_empty()
    }

    /// Lists golden files that were not produced, produced files without a
    /// golden, and changed files, then shows a short unified diff for each
    /// changed text file and byte counts for binary content.
    #[must_use]
    pub fn report(&self) -> String {
        let mut report = String::new();
        for path in &self.missing {
            let _ = writeln!(report, "  not produced  {}", path.display());
        }
        for path in &self.added {
            let _ = writeln!(report, "  unexpected    {}", path.display());
        }
        for (path, _, _) in &self.changed {
            let _ = writeln!(report, "  changed       {}", path.display());
        }
        for (path, expected, actual) in &self.changed {
            let _ = writeln!(
                report,
                "\n--- {} (golden)\n+++ {} (actual)",
                path.display(),
                path.display()
            );
            match (std::str::from_utf8(expected), std::str::from_utf8(actual)) {
                (Ok(expected), Ok(actual)) => {
                    let diff = TextDiff::from_lines(expected, actual)
                        .unified_diff()
                        .context_radius(2)
                        .to_string();
                    let lines = diff.lines().collect::<Vec<_>>();
                    for line in lines.iter().take(DIFF_LINES_PER_FILE) {
                        let _ = writeln!(report, "{line}");
                    }
                    if lines.len() > DIFF_LINES_PER_FILE {
                        let _ = writeln!(
                            report,
                            "... {} more diff lines",
                            lines.len() - DIFF_LINES_PER_FILE
                        );
                    }
                }
                _ => {
                    let _ = writeln!(
                        report,
                        "binary content: golden {} bytes, actual {} bytes",
                        expected.len(),
                        actual.len()
                    );
                }
            }
        }
        report
    }
}
