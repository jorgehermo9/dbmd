//! Bounded, read-only loading of the authored inputs an OKF bundle merges.
//!
//! This module owns what is specific to OKF: a metadata TOML file and an
//! authored content tree, their size and shape limits, and their validation
//! into [`OkfKnowledge`]. Whether the paths may be read at all relative to the
//! project and the artifact destination is the caller's filesystem policy.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use thiserror::Error;

use super::{OkfError, OkfKnowledge, OkfMetadata};
use crate::{ArtifactContent, ArtifactPath};

const METADATA_BYTES: u64 = 1024 * 1024;
const FILE_BYTES: u64 = 16 * 1024 * 1024;
const TREE_BYTES: u64 = 64 * 1024 * 1024;
const TREE_ENTRIES: u64 = 4096;
const TREE_DEPTH: u64 = 32;

impl OkfKnowledge {
    /// Reads and validates the configured authored inputs.
    ///
    /// Each input is decided by its own configuration value: an absent
    /// `metadata` path contributes no overlays and an absent `content` path no
    /// files, so with neither the result equals [`OkfKnowledge::default`].
    /// Nothing is discovered implicitly, and a configured input that is
    /// missing or invalid is an error rather than empty knowledge.
    ///
    /// # Errors
    ///
    /// Returns [`OkfInputError`] when an input is missing, is a symlink or
    /// special file, exceeds a size, entry, or depth limit, is not valid
    /// UTF-8 where text is required, or violates the OKF knowledge contract.
    pub fn load(metadata: Option<&Path>, content: Option<&Path>) -> Result<Self, OkfInputError> {
        if metadata.is_none() && content.is_none() {
            return Ok(Self::default());
        }
        let metadata = match metadata {
            Some(path) => parse_metadata(path)?,
            None => OkfMetadata::default(),
        };
        let mut files = BTreeMap::new();
        if let Some(root) = content {
            require_directory(root)?;
            read_tree(root, root, 0, &mut TreeBudget::default(), &mut files)?;
        }
        Self::new(metadata, files).map_err(Into::into)
    }
}

fn parse_metadata(path: &Path) -> Result<OkfMetadata, OkfInputError> {
    let text = text_file(path, METADATA_BYTES, "metadata byte")?;
    toml::from_str::<OkfMetadata>(&text).map_err(|error| {
        // Report only the position: the parser's message can echo authored
        // values, which may be sensitive.
        let offset = error.span().map_or(0, |span| span.start);
        let before = text.get(..offset).unwrap_or("");
        OkfInputError::MetadataParse {
            path: path.to_path_buf(),
            line: before.bytes().filter(|byte| *byte == b'\n').count() + 1,
            column: before
                .rsplit_once('\n')
                .map_or(before.len(), |(_, line)| line.len())
                + 1,
        }
    })
}

fn read_tree(
    root: &Path,
    directory: &Path,
    depth: u64,
    budget: &mut TreeBudget,
    files: &mut BTreeMap<ArtifactPath, ArtifactContent>,
) -> Result<(), OkfInputError> {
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
                Err(_) => return Err(OkfInputError::InvalidUtf8(path)),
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
    fn entry(&mut self, path: &Path) -> Result<(), OkfInputError> {
        self.entries = self
            .entries
            .checked_add(1)
            .filter(|count| *count <= TREE_ENTRIES)
            .ok_or_else(|| limit(path, "tree entry", TREE_ENTRIES))?;
        Ok(())
    }

    fn bytes(&mut self, path: &Path, additional: u64) -> Result<(), OkfInputError> {
        self.bytes = self
            .bytes
            .checked_add(additional)
            .filter(|count| *count <= TREE_BYTES)
            .ok_or_else(|| limit(path, "total content byte", TREE_BYTES))?;
        Ok(())
    }
}

fn inspect(path: &Path) -> Result<fs::Metadata, OkfInputError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| read_error(path, source))?;
    if metadata.file_type().is_symlink() {
        return Err(unsafe_input(path, "symbolic links are not supported"));
    }
    Ok(metadata)
}

fn require_directory(path: &Path) -> Result<(), OkfInputError> {
    if !inspect(path)?.is_dir() {
        return Err(unsafe_input(path, "expected a directory"));
    }
    Ok(())
}

fn file_bytes(path: &Path, maximum: u64, name: &'static str) -> Result<Vec<u8>, OkfInputError> {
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

fn text_file(path: &Path, maximum: u64, name: &'static str) -> Result<String, OkfInputError> {
    String::from_utf8(file_bytes(path, maximum, name)?)
        .map_err(|_| OkfInputError::InvalidUtf8(path.to_path_buf()))
}

fn artifact_path(root: &Path, path: &Path) -> Result<ArtifactPath, OkfInputError> {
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

fn unsafe_input(path: &Path, reason: &'static str) -> OkfInputError {
    OkfInputError::UnsafeInput {
        path: path.to_path_buf(),
        reason,
    }
}

fn read_error(path: &Path, source: io::Error) -> OkfInputError {
    OkfInputError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn limit(path: &Path, limit: &'static str, maximum: u64) -> OkfInputError {
    OkfInputError::Limit {
        path: path.to_path_buf(),
        limit,
        maximum,
    }
}

/// An authored OKF input could not be read safely or validated.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum OkfInputError {
    /// An input could not be read.
    #[error("failed to read OKF input `{path}`")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// An input has a shape OKF does not read.
    #[error("unsafe OKF input `{path}`: {reason}")]
    UnsafeInput { path: PathBuf, reason: &'static str },
    /// An input exceeds a bounded-read limit.
    #[error("OKF input `{path}` exceeds {limit} limit ({maximum})")]
    Limit {
        path: PathBuf,
        limit: &'static str,
        maximum: u64,
    },
    /// Text input is not valid UTF-8.
    #[error("OKF input `{0}` must contain valid UTF-8 text")]
    InvalidUtf8(PathBuf),
    /// Metadata is not valid TOML; only the position is reported.
    #[error("invalid OKF metadata TOML in `{path}` at line {line}, column {column}")]
    MetadataParse {
        path: PathBuf,
        line: usize,
        column: usize,
    },
    /// The inputs violate the OKF knowledge contract.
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
            OkfInputError::UnsafeInput {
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
            Err(OkfInputError::Limit {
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
            Err(OkfInputError::Limit { .. })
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
            Err(OkfInputError::Limit {
                limit: "tree entry",
                ..
            })
        ));
    }

    #[test]
    fn no_configured_inputs_is_the_default_knowledge_without_touching_the_filesystem() {
        let loaded = OkfKnowledge::load(None, None).expect("absent inputs are valid");

        assert!(loaded.files.is_empty());
    }
}
