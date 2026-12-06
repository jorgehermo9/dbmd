use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

use dbmd_render::{ArtifactContent, RenderedArtifact};
use similar::TextDiff;
use tempfile::{NamedTempFile, TempDir};
use thiserror::Error;

pub(super) struct ValidatedOutputPath {
    path: PathBuf,
    project_root: Option<PathBuf>,
    repository_root: Option<PathBuf>,
}

impl ValidatedOutputPath {
    pub fn as_path(&self) -> &Path {
        &self.path
    }

    pub fn into_path(self) -> PathBuf {
        self.path
    }
}

pub(super) fn validate(
    path: &Path,
    shape: crate::config::DestinationShape,
    project_root: Option<&Path>,
    repository_root: Option<&Path>,
) -> Result<ValidatedOutputPath, OutputError> {
    match shape {
        crate::config::DestinationShape::File => {
            validate_ancestor_symlinks(path, repository_root.or(project_root))?;
            validate_file(path)
        }
        crate::config::DestinationShape::Directory => {
            validate_directory(path, project_root, repository_root)
        }
    }?;
    Ok(ValidatedOutputPath {
        path: path.to_path_buf(),
        project_root: project_root.map(Path::to_path_buf),
        repository_root: repository_root.map(Path::to_path_buf),
    })
}

pub(super) fn replace(
    destination: &ValidatedOutputPath,
    artifact: &RenderedArtifact,
) -> Result<usize, OutputError> {
    let path = destination.as_path();
    match artifact {
        RenderedArtifact::File(contents) => {
            replace_file(path, contents.as_bytes())?;
            Ok(contents.len())
        }
        RenderedArtifact::Directory(files) => {
            replace_directory(
                path,
                files,
                destination.project_root.as_deref(),
                destination.repository_root.as_deref(),
            )?;
            Ok(files.values().map(ArtifactContent::len).sum())
        }
    }
}

pub(super) fn probe_writable(destination: &ValidatedOutputPath) -> Result<(), OutputError> {
    let mut candidate = artifact_parent(destination.as_path());
    loop {
        match fs::symlink_metadata(candidate) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
                NamedTempFile::new_in(candidate).map_err(|source| OutputError::Temporary {
                    path: candidate.to_path_buf(),
                    source,
                })?;
                return Ok(());
            }
            Ok(_) => return Err(OutputError::UnsafePath(candidate.to_path_buf())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                candidate = candidate
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .ok_or_else(|| OutputError::UnsafePath(destination.as_path().to_path_buf()))?;
            }
            Err(source) => {
                return Err(OutputError::Inspect {
                    path: candidate.to_path_buf(),
                    source,
                });
            }
        }
    }
}

pub(super) struct Comparison {
    pub changes: Vec<crate::ArtifactChange>,
    pub diff: Option<String>,
}

pub(super) fn compare(
    destination: &ValidatedOutputPath,
    artifact: &RenderedArtifact,
    include_diff: bool,
) -> Result<Comparison, OutputError> {
    let path = destination.as_path();
    match artifact {
        RenderedArtifact::File(fresh) => compare_file(path, fresh.as_bytes(), include_diff),
        RenderedArtifact::Directory(fresh) => compare_directory(
            path,
            fresh,
            include_diff,
            destination.project_root.as_deref(),
            destination.repository_root.as_deref(),
        ),
    }
}

fn compare_file(path: &Path, fresh: &[u8], include_diff: bool) -> Result<Comparison, OutputError> {
    validate_file(path)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("artifact")
        .to_string();
    let canonical = match fs::read(path) {
        Ok(contents) => Some(contents),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(source) => {
            return Err(OutputError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let kind = match canonical.as_deref() {
        None => Some(crate::ArtifactChangeKind::Added),
        Some(contents) if contents != fresh => Some(crate::ArtifactChangeKind::Modified),
        Some(_) => None,
    };
    let changes = kind
        .map(|kind| {
            vec![crate::ArtifactChange {
                path: name.clone(),
                kind,
            }]
        })
        .unwrap_or_default();
    let diff = if include_diff && !changes.is_empty() {
        Some(unified_diff(
            canonical.as_deref().unwrap_or_default(),
            fresh,
            &name,
        ))
    } else {
        None
    };
    Ok(Comparison { changes, diff })
}

fn compare_directory(
    path: &Path,
    fresh: &std::collections::BTreeMap<dbmd_render::ArtifactPath, ArtifactContent>,
    include_diff: bool,
    project_root: Option<&Path>,
    repository_root: Option<&Path>,
) -> Result<Comparison, OutputError> {
    validate_directory(path, project_root, repository_root)?;
    let mut canonical = std::collections::BTreeMap::new();
    match fs::symlink_metadata(path) {
        Ok(_) => read_directory(path, path, &mut canonical)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(OutputError::Inspect {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    let fresh = fresh
        .iter()
        .map(|(path, contents)| (path.as_str().to_string(), contents.as_bytes()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let paths = canonical
        .keys()
        .chain(fresh.keys())
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    let mut changes = Vec::new();
    let mut diff = String::new();
    for relative in paths {
        let canonical_bytes = canonical.get(&relative).map(Vec::as_slice);
        let fresh_bytes = fresh.get(&relative).copied();
        let kind = match (canonical_bytes, fresh_bytes) {
            (None, Some(_)) => Some(crate::ArtifactChangeKind::Added),
            (Some(_), None) => Some(crate::ArtifactChangeKind::Deleted),
            (Some(left), Some(right)) if left != right => Some(crate::ArtifactChangeKind::Modified),
            _ => None,
        };
        if let Some(kind) = kind {
            changes.push(crate::ArtifactChange {
                path: relative.clone(),
                kind,
            });
            if include_diff {
                if !diff.is_empty() {
                    diff.push('\n');
                }
                diff.push_str(&unified_diff(
                    canonical_bytes.unwrap_or_default(),
                    fresh_bytes.unwrap_or_default(),
                    &relative,
                ));
            }
        }
    }
    Ok(Comparison {
        changes,
        diff: (include_diff && !diff.is_empty()).then_some(diff),
    })
}

fn read_directory(
    root: &Path,
    directory: &Path,
    files: &mut std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<(), OutputError> {
    let mut entries = fs::read_dir(directory)
        .map_err(|source| OutputError::Read {
            path: directory.to_path_buf(),
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| OutputError::Read {
            path: directory.to_path_buf(),
            source,
        })?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let file_type = entry.file_type().map_err(|source| OutputError::Read {
            path: entry.path(),
            source,
        })?;
        if file_type.is_symlink() {
            return Err(OutputError::UnsafePath(entry.path()));
        }
        if file_type.is_dir() {
            read_directory(root, &entry.path(), files)?;
        } else if file_type.is_file() {
            let relative = entry
                .path()
                .strip_prefix(root)
                .map_err(|_| OutputError::UnsafePath(entry.path()))?
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            let contents = fs::read(entry.path()).map_err(|source| OutputError::Read {
                path: entry.path(),
                source,
            })?;
            files.insert(relative, contents);
        } else {
            return Err(OutputError::UnsafePath(entry.path()));
        }
    }
    Ok(())
}

fn unified_diff(canonical: &[u8], fresh: &[u8], path: &str) -> String {
    match (std::str::from_utf8(canonical), std::str::from_utf8(fresh)) {
        (Ok(canonical), Ok(fresh)) => TextDiff::from_lines(canonical, fresh)
            .unified_diff()
            .header(&format!("a/{path}"), &format!("b/{path}"))
            .to_string(),
        _ => format!("Binary files a/{path} and b/{path} differ\n"),
    }
}

fn replace_file(path: &Path, contents: &[u8]) -> Result<(), OutputError> {
    validate_file(path)?;
    let parent = artifact_parent(path);
    fs::create_dir_all(parent).map_err(|source| OutputError::CreateParent {
        path: parent.to_path_buf(),
        source,
    })?;

    let mut temporary = NamedTempFile::new_in(parent).map_err(|source| OutputError::Temporary {
        path: parent.to_path_buf(),
        source,
    })?;
    temporary
        .write_all(contents)
        .and_then(|()| temporary.flush())
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|source| OutputError::Write {
            path: path.to_path_buf(),
            source,
        })?;
    temporary
        .persist(path)
        .map_err(|error| OutputError::Replace {
            path: path.to_path_buf(),
            source: error.error,
        })?;
    Ok(())
}

fn replace_directory(
    path: &Path,
    files: &std::collections::BTreeMap<dbmd_render::ArtifactPath, ArtifactContent>,
    project_root: Option<&Path>,
    repository_root: Option<&Path>,
) -> Result<(), OutputError> {
    validate_directory(path, project_root, repository_root)?;
    let parent = artifact_parent(path);
    fs::create_dir_all(parent).map_err(|source| OutputError::CreateParent {
        path: parent.to_path_buf(),
        source,
    })?;
    let staging = TempDir::new_in(parent).map_err(|source| OutputError::Temporary {
        path: parent.to_path_buf(),
        source,
    })?;
    let payload = staging.path().join("artifact");
    fs::create_dir(&payload).map_err(|source| OutputError::Temporary {
        path: parent.to_path_buf(),
        source,
    })?;
    for (relative, contents) in files {
        let destination = payload.join(relative.as_str());
        let destination_parent = destination.parent().unwrap_or(&payload);
        fs::create_dir_all(destination_parent).map_err(|source| OutputError::Write {
            path: destination.clone(),
            source,
        })?;
        let mut file = fs::File::create(&destination).map_err(|source| OutputError::Write {
            path: destination.clone(),
            source,
        })?;
        file.write_all(contents.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|source| OutputError::Write {
                path: destination,
                source,
            })?;
    }

    let previous = staging.path().join("previous");
    let existed = match fs::symlink_metadata(path) {
        Ok(_) => {
            fs::rename(path, &previous).map_err(|source| OutputError::Replace {
                path: path.to_path_buf(),
                source,
            })?;
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(source) => {
            return Err(OutputError::Inspect {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    if let Err(source) = fs::rename(&payload, path) {
        if existed {
            if let Err(rollback) = fs::rename(&previous, path) {
                return Err(OutputError::Rollback {
                    path: path.to_path_buf(),
                    replace: source,
                    rollback,
                });
            }
        }
        return Err(OutputError::Replace {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

fn validate_file(path: &Path) -> Result<(), OutputError> {
    validate_common(path)?;
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(OutputError::UnsafePath(path.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(OutputError::Inspect {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn validate_directory(
    path: &Path,
    project_root: Option<&Path>,
    repository_root: Option<&Path>,
) -> Result<(), OutputError> {
    validate_common(path)?;
    let ownership_root = repository_root.or(project_root);
    if ownership_root.is_some_and(|root| !path.starts_with(root))
        || project_root.is_some_and(|root| paths_lexically_equal(path, root))
        || repository_root.is_some_and(|root| paths_lexically_equal(path, root))
        || std::env::var_os("HOME")
            .as_deref()
            .is_some_and(|home| paths_lexically_equal(path, Path::new(home)))
    {
        return Err(OutputError::UnsafePath(path.to_path_buf()));
    }
    validate_ancestor_symlinks(path, ownership_root)?;
    if path
        .components()
        .any(|component| component.as_os_str() == ".git")
    {
        return Err(OutputError::UnsafePath(path.to_path_buf()));
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(OutputError::UnsafePath(path.to_path_buf()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(OutputError::Inspect {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Checks that local artifact inputs may be read: no symlinked path component
/// below the nearest ancestor shared with `project_root`, and no overlap with
/// any artifact destination in either direction, so a render can never read
/// what it replaces. A missing input ends its check; the format's loader
/// reports it.
pub(super) fn validate_inputs(
    inputs: &[&Path],
    destinations: &[&Path],
    project_root: Option<&Path>,
) -> Result<(), OutputError> {
    for input in inputs {
        reject_input_symlink_ancestors(input, project_root)?;
        let canonical_input = match fs::canonicalize(input) {
            Ok(path) => path,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(OutputError::Inspect {
                    path: input.to_path_buf(),
                    source,
                })
            }
        };
        for destination in destinations {
            let canonical_destination = prospective_canonical(destination)?;
            if canonical_input.starts_with(&canonical_destination)
                || canonical_destination.starts_with(&canonical_input)
            {
                return Err(OutputError::InputOverlap {
                    input: input.to_path_buf(),
                    destination: destination.to_path_buf(),
                });
            }
        }
    }
    Ok(())
}

fn reject_input_symlink_ancestors(input: &Path, root: Option<&Path>) -> Result<(), OutputError> {
    // Walk the path as written, not lexically normalized: `link/../x` must
    // still inspect `link`, because the operating system follows it.
    let absolute = absolute_path(input)?;
    let root = root.map(absolute_lexical).transpose()?;
    let start = root
        .as_deref()
        .and_then(|root| {
            root.ancestors()
                .find(|ancestor| absolute.starts_with(ancestor))
        })
        .map(Path::to_path_buf);
    let (mut candidate, relative) = match &start {
        Some(start) => (
            start.clone(),
            absolute
                .strip_prefix(start)
                .map_err(|_| OutputError::UnsafePath(input.to_path_buf()))?,
        ),
        None => (PathBuf::new(), absolute.as_path()),
    };
    for component in relative.components() {
        candidate.push(component);
        match fs::symlink_metadata(&candidate) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(OutputError::SymlinkedInput {
                    input: input.to_path_buf(),
                    component: candidate,
                });
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(OutputError::Inspect {
                    path: candidate,
                    source,
                })
            }
        }
    }
    Ok(())
}

fn prospective_canonical(path: &Path) -> Result<PathBuf, OutputError> {
    let absolute = absolute_lexical(path)?;
    let mut ancestor = absolute.as_path();
    loop {
        match fs::canonicalize(ancestor) {
            Ok(canonical) => {
                let remainder = absolute
                    .strip_prefix(ancestor)
                    .map_err(|_| OutputError::UnsafePath(path.to_path_buf()))?;
                return Ok(canonical.join(remainder));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                ancestor = ancestor.parent().ok_or_else(|| OutputError::Inspect {
                    path: path.to_path_buf(),
                    source: error,
                })?;
            }
            Err(source) => {
                return Err(OutputError::Inspect {
                    path: path.to_path_buf(),
                    source,
                })
            }
        }
    }
}

fn absolute_path(path: &Path) -> Result<PathBuf, OutputError> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    Ok(std::env::current_dir()
        .map_err(|source| OutputError::Inspect {
            path: path.to_path_buf(),
            source,
        })?
        .join(path))
}

fn absolute_lexical(path: &Path) -> Result<PathBuf, OutputError> {
    let absolute = absolute_path(path)?;
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    Ok(normalized)
}

fn validate_ancestor_symlinks(path: &Path, root: Option<&Path>) -> Result<(), OutputError> {
    let Some(root) = root.filter(|root| path.starts_with(root)) else {
        return Ok(());
    };
    let relative = path
        .strip_prefix(root)
        .map_err(|_| OutputError::UnsafePath(path.to_path_buf()))?;
    let mut candidate = root.to_path_buf();
    for component in relative.components() {
        candidate.push(component);
        match fs::symlink_metadata(&candidate) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(OutputError::UnsafePath(path.to_path_buf()));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(OutputError::Inspect {
                    path: candidate,
                    source,
                });
            }
        }
    }
    Ok(())
}

fn paths_lexically_equal(left: &Path, right: &Path) -> bool {
    left.components().eq(right.components())
}

fn validate_common(path: &Path) -> Result<(), OutputError> {
    if path.as_os_str().is_empty()
        || path.file_name().is_none()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(OutputError::UnsafePath(path.to_path_buf()));
    }
    Ok(())
}

fn artifact_parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

#[derive(Debug, Error)]
pub enum OutputError {
    #[error("unsafe artifact output path `{0}`")]
    UnsafePath(PathBuf),
    #[error("artifact input `{input}` overlaps artifact destination `{destination}`")]
    InputOverlap {
        input: PathBuf,
        destination: PathBuf,
    },
    #[error("artifact input `{input}` has a symbolic link component `{component}`; symbolic links are not supported")]
    SymlinkedInput { input: PathBuf, component: PathBuf },
    #[error("failed to inspect output path `{path}`")]
    Inspect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to create output parent `{path}`")]
    CreateParent {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to create temporary output beside `{path}`")]
    Temporary {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to write temporary output for `{path}`")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to read canonical artifact `{path}`")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to atomically replace output `{path}`")]
    Replace {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to replace output `{path}` and restore the previous artifact")]
    Rollback {
        path: PathBuf,
        replace: io::Error,
        rollback: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::unified_diff;

    #[test]
    fn binary_diffs_are_reported_without_lossy_text_decoding() {
        assert_eq!(
            unified_diff(&[0xFF, 0x00], &[0xFE, 0x00], "diagram.png"),
            "Binary files a/diagram.png and b/diagram.png differ\n"
        );
    }

    #[test]
    fn utf8_diffs_retain_the_exact_textual_change() {
        let diff = unified_diff("café\n".as_bytes(), "cafè\n".as_bytes(), "catalog.md");

        assert!(diff.contains("-café"));
        assert!(diff.contains("+cafè"));
    }
}
