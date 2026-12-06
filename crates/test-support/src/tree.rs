//! Format-agnostic artifact trees and their readable snapshot serialization.
//!
//! Any artifact, from any format, is a map of relative path to bytes. The
//! serializer turns it into one reviewable text document: each text file
//! verbatim under a `── path ──` header, and each binary file as its size and
//! SHA-256 digest.

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

const NO_FINAL_NEWLINE: &str = "\\ no newline at end of file\n";

/// A set of files keyed by relative path in deterministic order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtifactTree {
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl ArtifactTree {
    /// Reads a file or directory. Directory entries are keyed relative to the
    /// directory; a single file is keyed by its own name.
    ///
    /// # Errors
    ///
    /// Returns an error when `path` is missing or unreadable, or contains a
    /// symbolic link.
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut tree = Self::default();
        if path.is_file() {
            let name = path
                .file_name()
                .ok_or_else(|| io::Error::other("artifact file has no name"))?;
            tree.files.insert(PathBuf::from(name), fs::read(path)?);
        } else {
            tree.visit(path, path)?;
        }
        Ok(tree)
    }

    /// Reads a directory's contents, or an empty tree when it is absent.
    ///
    /// # Errors
    ///
    /// Returns an error when an entry cannot be read.
    pub fn read_dir_or_empty(path: &Path) -> io::Result<Self> {
        let mut tree = Self::default();
        if path.is_dir() {
            tree.visit(path, path)?;
        }
        Ok(tree)
    }

    fn visit(&mut self, root: &Path, current: &Path) -> io::Result<()> {
        let mut entries = fs::read_dir(current)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                return Err(io::Error::other(format!(
                    "`{}` is a symbolic link; artifact trees hold regular files only",
                    path.display()
                )));
            }
            if kind.is_dir() {
                self.visit(root, &path)?;
            } else {
                let relative = path
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_path_buf();
                self.files.insert(relative, fs::read(&path)?);
            }
        }
        Ok(())
    }

    /// Adds or replaces one file.
    pub fn insert(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(path.into(), bytes.into());
    }

    /// Keeps only the files whose path satisfies `keep`.
    pub fn retain(&mut self, mut keep: impl FnMut(&Path) -> bool) {
        self.files.retain(|path, _| keep(path));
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

    /// Serializes the tree into one readable snapshot document.
    #[must_use]
    pub fn to_snapshot(&self) -> String {
        if self.files.is_empty() {
            return "(no files)\n".to_owned();
        }
        let mut snapshot = String::new();
        for (index, (path, bytes)) in self.files.iter().enumerate() {
            if index > 0 {
                snapshot.push('\n');
            }
            write_entry(&mut snapshot, "", path, bytes);
        }
        snapshot
    }

    /// Serializes what changed from `before` to `after`: added files and the
    /// new content of changed files in full, removed files by path only.
    #[must_use]
    pub fn effects(before: &Self, after: &Self) -> String {
        let mut snapshot = String::new();
        for (path, bytes) in &after.files {
            let marker = match before.files.get(path) {
                None => "added",
                Some(old) if old != bytes => "changed",
                Some(_) => continue,
            };
            if !snapshot.is_empty() {
                snapshot.push('\n');
            }
            write_entry(&mut snapshot, marker, path, bytes);
        }
        for path in before
            .files
            .keys()
            .filter(|path| !after.files.contains_key(*path))
        {
            if !snapshot.is_empty() {
                snapshot.push('\n');
            }
            let _ = writeln!(snapshot, "── removed {} ──", display(path));
        }
        if snapshot.is_empty() {
            snapshot.push_str("(no filesystem changes)\n");
        }
        snapshot
    }
}

fn display(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn write_entry(snapshot: &mut String, marker: &str, path: &Path, bytes: &[u8]) {
    let marker = if marker.is_empty() {
        String::new()
    } else {
        format!("{marker} ")
    };
    match std::str::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => {
            let _ = writeln!(snapshot, "── {marker}{} ──", display(path));
            snapshot.push_str(text);
            if !text.is_empty() && !text.ends_with('\n') {
                snapshot.push('\n');
                snapshot.push_str(NO_FINAL_NEWLINE);
            }
        }
        _ => {
            let digest = Sha256::digest(bytes);
            let _ = writeln!(
                snapshot,
                "── {marker}{} ── binary, {} bytes, sha256 {digest:x}",
                display(path),
                bytes.len()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_are_verbatim_under_ordered_headers() {
        let mut tree = ArtifactTree::default();
        tree.insert("z.md", "last\n");
        tree.insert("a/b.md", "# Title\n\nBody\n");

        assert_eq!(
            tree.to_snapshot(),
            "── a/b.md ──\n# Title\n\nBody\n\n── z.md ──\nlast\n"
        );
    }

    #[test]
    fn binary_files_show_size_and_digest_and_missing_final_newlines_are_marked() {
        let mut tree = ArtifactTree::default();
        tree.insert("blob.bin", vec![0xff, 0, 0xfe]);
        tree.insert("tail.txt", "no newline");

        let snapshot = tree.to_snapshot();

        let digest = format!("{:x}", Sha256::digest([0xff, 0, 0xfe]));
        assert!(
            snapshot.starts_with(&format!(
                "── blob.bin ── binary, 3 bytes, sha256 {digest}\n"
            )),
            "{snapshot}"
        );
        assert!(snapshot.ends_with("── tail.txt ──\nno newline\n\\ no newline at end of file\n"));
    }

    #[test]
    fn effects_list_added_changed_and_removed_files() {
        let mut before = ArtifactTree::default();
        before.insert("kept.md", "same\n");
        before.insert("edited.md", "old\n");
        before.insert("gone.md", "bye\n");
        let mut after = before.clone();
        after.insert("edited.md", "new\n");
        after.insert("new.md", "hello\n");
        after.retain(|path| path != Path::new("gone.md"));

        assert_eq!(
            ArtifactTree::effects(&before, &after),
            "── changed edited.md ──\nnew\n\n── added new.md ──\nhello\n\n── removed gone.md ──\n"
        );
        assert_eq!(
            ArtifactTree::effects(&before, &before),
            "(no filesystem changes)\n"
        );
    }
}
