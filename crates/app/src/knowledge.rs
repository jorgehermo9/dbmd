//! Bounded, read-only loading of authored inputs before database introspection.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

use dbmd_render::{ArtifactContent, ArtifactPath, OkfError, OkfKnowledge, OkfMetadata};
use thiserror::Error;

use crate::config::ArtifactPlan;

const METADATA_BYTES: u64 = 1024 * 1024;
const FILE_BYTES: u64 = 16 * 1024 * 1024;
const TREE_BYTES: u64 = 64 * 1024 * 1024;
const TREE_ENTRIES: u64 = 4096;
const TREE_DEPTH: u64 = 32;

/// Loads the authored OKF knowledge a plan configures; the one loader shared
/// by render, verify, explain, and doctor.
///
/// Knowledge is empty only when the plan configures none: a native format, or
/// an OKF bundle without `metadata` and `content`. Inputs are never discovered
/// implicitly, and a configured input that is missing or invalid is an error,
/// never a fallback to empty knowledge.
pub(super) fn load(
    plan: &ArtifactPlan,
    project_root: Option<&Path>,
) -> Result<OkfKnowledge, KnowledgeError> {
    let ArtifactPlan::OkfBundle {
        metadata,
        content,
        destination,
        ..
    } = plan
    else {
        return Ok(OkfKnowledge::default());
    };
    if metadata.is_none() && content.is_none() {
        return Ok(OkfKnowledge::default());
    }
    for input in [metadata.as_deref(), content.as_deref()]
        .into_iter()
        .flatten()
    {
        reject_symlink_ancestors(input, project_root)?;
        for output in [
            destination.effective.as_deref(),
            destination.canonical.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            reject_overlap(input, output)?;
        }
    }

    let metadata = match metadata {
        Some(path) => {
            let text = text_file(path, METADATA_BYTES, "metadata byte")?;
            toml::from_str::<OkfMetadata>(&text).map_err(|error| {
                let offset = error.span().map_or(0, |span| span.start);
                let before = text.get(..offset).unwrap_or("");
                KnowledgeError::MetadataParse {
                    path: path.clone(),
                    line: before.bytes().filter(|byte| *byte == b'\n').count() + 1,
                    column: before
                        .rsplit_once('\n')
                        .map_or(before.len(), |(_, line)| line.len())
                        + 1,
                }
            })?
        }
        None => OkfMetadata::default(),
    };
    let mut files = BTreeMap::new();
    if let Some(root) = content {
        require_directory(root)?;
        read_tree(root, root, 0, &mut TreeBudget::default(), &mut files)?;
    }
    OkfKnowledge::new(metadata, files).map_err(Into::into)
}

fn read_tree(
    root: &Path,
    directory: &Path,
    depth: u64,
    budget: &mut TreeBudget,
    files: &mut BTreeMap<ArtifactPath, ArtifactContent>,
) -> Result<(), KnowledgeError> {
    if depth > TREE_DEPTH {
        return Err(limit(directory, "directory depth", TREE_DEPTH));
    }
    let entries = fs::read_dir(directory).map_err(|source| read_error(directory, source))?;
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| read_error(directory, source))?;
        budget.entry(directory)?;
        paths.push(entry.path());
    }
    paths.sort();
    for path in paths {
        let metadata = inspect(&path)?;
        if metadata.is_dir() {
            read_tree(root, &path, depth + 1, budget, files)?;
        } else if metadata.is_file() {
            let relative = artifact_path(root, &path)?;
            let bytes = file_bytes(&path, FILE_BYTES, "individual file byte")?;
            budget.bytes(&path, bytes.len() as u64)?;
            let content = match String::from_utf8(bytes) {
                Ok(text) => ArtifactContent::Text(text),
                Err(error) if !relative.as_str().ends_with(".md") => {
                    ArtifactContent::Binary(error.into_bytes())
                }
                Err(_) => return Err(KnowledgeError::InvalidUtf8(path)),
            };
            files.insert(relative, content);
        } else {
            return Err(unsafe_input(&path, "expected a regular file or directory"));
        }
    }
    Ok(())
}

#[derive(Default)]
struct TreeBudget {
    entries: u64,
    bytes: u64,
}

impl TreeBudget {
    fn entry(&mut self, path: &Path) -> Result<(), KnowledgeError> {
        self.entries = self
            .entries
            .checked_add(1)
            .filter(|count| *count <= TREE_ENTRIES)
            .ok_or_else(|| limit(path, "tree entry", TREE_ENTRIES))?;
        Ok(())
    }

    fn bytes(&mut self, path: &Path, additional: u64) -> Result<(), KnowledgeError> {
        self.bytes = self
            .bytes
            .checked_add(additional)
            .filter(|count| *count <= TREE_BYTES)
            .ok_or_else(|| limit(path, "total content byte", TREE_BYTES))?;
        Ok(())
    }
}

fn inspect(path: &Path) -> Result<fs::Metadata, KnowledgeError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| read_error(path, source))?;
    if metadata.file_type().is_symlink() {
        return Err(unsafe_input(path, "symbolic links are not supported"));
    }
    Ok(metadata)
}

fn require_directory(path: &Path) -> Result<(), KnowledgeError> {
    if !inspect(path)?.is_dir() {
        return Err(unsafe_input(path, "expected a directory"));
    }
    Ok(())
}

fn file_bytes(path: &Path, maximum: u64, name: &'static str) -> Result<Vec<u8>, KnowledgeError> {
    let metadata = inspect(path)?;
    if !metadata.is_file() {
        return Err(unsafe_input(path, "expected a regular file"));
    }
    if metadata.len() > maximum {
        return Err(limit(path, name, maximum));
    }
    let file = fs::File::open(path).map_err(|source| read_error(path, source))?;
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| read_error(path, source))?;
    if bytes.len() as u64 > maximum {
        return Err(limit(path, name, maximum));
    }
    Ok(bytes)
}

fn text_file(path: &Path, maximum: u64, name: &'static str) -> Result<String, KnowledgeError> {
    String::from_utf8(file_bytes(path, maximum, name)?)
        .map_err(|_| KnowledgeError::InvalidUtf8(path.to_path_buf()))
}

fn artifact_path(root: &Path, path: &Path) -> Result<ArtifactPath, KnowledgeError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| unsafe_input(path, "input is outside the authored content root"))?;
    let text = relative
        .to_str()
        .ok_or_else(|| unsafe_input(path, "artifact filenames must be valid UTF-8"))?;
    text.replace(std::path::MAIN_SEPARATOR, "/")
        .parse()
        .map_err(|_| unsafe_input(path, "expected a portable relative artifact path"))
}

fn reject_symlink_ancestors(
    path: &Path,
    project_root: Option<&Path>,
) -> Result<(), KnowledgeError> {
    let absolute = absolute_path(path)?;
    let root = project_root.map(absolute_lexical).transpose()?;
    if let Some(root) = root.as_ref().and_then(|root| {
        root.ancestors()
            .find(|ancestor| absolute.starts_with(ancestor))
    }) {
        let mut candidate = root.to_path_buf();
        let relative = absolute
            .strip_prefix(root)
            .map_err(|_| unsafe_input(path, "invalid project-relative input path"))?;
        for component in relative.components() {
            candidate.push(component);
            inspect(&candidate)?;
        }
    } else {
        inspect(path)?;
    }
    Ok(())
}

fn reject_overlap(input: &Path, output: &Path) -> Result<(), KnowledgeError> {
    let canonical_input = fs::canonicalize(input).map_err(|source| read_error(input, source))?;
    let canonical_output = prospective_canonical(output)?;
    if canonical_input.starts_with(&canonical_output)
        || canonical_output.starts_with(&canonical_input)
    {
        return Err(KnowledgeError::Overlap {
            input: input.to_path_buf(),
            output: output.to_path_buf(),
        });
    }
    Ok(())
}

fn prospective_canonical(path: &Path) -> Result<PathBuf, KnowledgeError> {
    let absolute = absolute_lexical(path)?;
    let mut ancestor = absolute.as_path();
    loop {
        match fs::canonicalize(ancestor) {
            Ok(canonical) => {
                let remainder = absolute
                    .strip_prefix(ancestor)
                    .map_err(|_| unsafe_input(path, "invalid output path"))?;
                return Ok(canonical.join(remainder));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                ancestor = ancestor.parent().ok_or_else(|| read_error(path, error))?;
            }
            Err(source) => return Err(read_error(path, source)),
        }
    }
}

fn absolute_lexical(path: &Path) -> Result<PathBuf, KnowledgeError> {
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

fn absolute_path(path: &Path) -> Result<PathBuf, KnowledgeError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()
            .map_err(|source| read_error(path, source))?
            .join(path))
    }
}

fn unsafe_input(path: &Path, reason: &'static str) -> KnowledgeError {
    KnowledgeError::UnsafeInput {
        path: path.to_path_buf(),
        reason,
    }
}

fn read_error(path: &Path, source: io::Error) -> KnowledgeError {
    KnowledgeError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn limit(path: &Path, limit: &'static str, maximum: u64) -> KnowledgeError {
    KnowledgeError::Limit {
        path: path.to_path_buf(),
        limit,
        maximum,
    }
}

/// An authored OKF input could not be read safely or validated.
#[derive(Debug, Error)]
pub enum KnowledgeError {
    #[error("failed to read OKF input `{path}`")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("unsafe OKF input `{path}`: {reason}")]
    UnsafeInput { path: PathBuf, reason: &'static str },
    #[error("OKF input `{input}` overlaps artifact destination `{output}`")]
    Overlap { input: PathBuf, output: PathBuf },
    #[error("OKF input `{path}` exceeds {limit} limit ({maximum})")]
    Limit {
        path: PathBuf,
        limit: &'static str,
        maximum: u64,
    },
    #[error("OKF input `{0}` must contain valid UTF-8 text")]
    InvalidUtf8(PathBuf),
    #[error("invalid OKF metadata TOML in `{path}` at line {line}, column {column}")]
    MetadataParse {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    #[error(transparent)]
    InvalidKnowledge(#[from] OkfError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn artifact_paths_reject_non_utf8_names_without_decoding_lossily() {
        use std::os::unix::ffi::OsStringExt;

        let root = Path::new("authored");
        let path = root.join(std::ffi::OsString::from_vec(vec![255]));

        let error =
            artifact_path(root, &path).expect_err("artifact filenames must remain valid UTF-8");

        assert!(matches!(
            error,
            KnowledgeError::UnsafeInput {
                reason: "artifact filenames must be valid UTF-8",
                ..
            }
        ));
    }

    #[test]
    fn content_byte_budget_accepts_the_exact_boundary_and_rejects_excess() {
        let mut budget = TreeBudget::default();
        assert!(budget.bytes(Path::new("authored"), TREE_BYTES).is_ok());
        assert!(matches!(
            budget.bytes(Path::new("authored"), 1),
            Err(KnowledgeError::Limit {
                limit: "total content byte",
                ..
            })
        ));
    }

    #[test]
    fn content_byte_budget_rejects_arithmetic_overflow() {
        let mut budget = TreeBudget {
            entries: 0,
            bytes: 1,
        };
        assert!(matches!(
            budget.bytes(Path::new("authored"), u64::MAX),
            Err(KnowledgeError::Limit { .. })
        ));
    }

    #[test]
    fn content_entry_budget_accepts_the_exact_boundary_and_rejects_excess() {
        let mut budget = TreeBudget {
            entries: TREE_ENTRIES - 1,
            bytes: 0,
        };
        assert!(budget.entry(Path::new("authored")).is_ok());
        assert!(matches!(
            budget.entry(Path::new("authored")),
            Err(KnowledgeError::Limit {
                limit: "tree entry",
                ..
            })
        ));
    }
}
