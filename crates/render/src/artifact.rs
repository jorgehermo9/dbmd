use std::{collections::BTreeMap, fmt, str::FromStr};

use thiserror::Error;

/// A validated, platform-independent relative path inside a directory artifact.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtifactPath(String);

impl ArtifactPath {
    /// Returns this path with `/` separators.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ArtifactPath {
    type Err = ArtifactPathError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let windows_drive_prefix = value
            .as_bytes()
            .get(..2)
            .is_some_and(|prefix| prefix[0].is_ascii_alphabetic() && prefix[1] == b':');
        if value.is_empty()
            || value.starts_with('/')
            || value.contains(['\\', '\0'])
            || windows_drive_prefix
        {
            return Err(ArtifactPathError(value.to_string()));
        }
        if value
            .split('/')
            .any(|component| component.is_empty() || matches!(component, "." | ".."))
        {
            return Err(ArtifactPathError(value.to_string()));
        }
        Ok(Self(value.to_string()))
    }
}

impl fmt::Display for ArtifactPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Why a relative artifact path was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid relative artifact path `{0}`")]
pub struct ArtifactPathError(String);

/// A complete generated artifact held in memory before writing or comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderedArtifact {
    /// One file containing the complete database context.
    File(ArtifactContent),
    /// A deterministic map from validated relative paths to file contents.
    Directory(BTreeMap<ArtifactPath, ArtifactContent>),
}

impl RenderedArtifact {
    /// Returns the file content when this artifact has file shape.
    #[must_use]
    pub const fn as_file(&self) -> Option<&ArtifactContent> {
        match self {
            Self::File(content) => Some(content),
            Self::Directory(_) => None,
        }
    }

    /// Returns the exact file bytes when this artifact has file shape.
    #[must_use]
    pub fn as_file_bytes(&self) -> Option<&[u8]> {
        self.as_file().map(ArtifactContent::as_bytes)
    }
}

/// Encoding-aware contents of one generated artifact file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactContent {
    /// Valid UTF-8 text assembled by a text format.
    Text(String),
    /// Encoding-agnostic binary data assembled by a binary format.
    Binary(Vec<u8>),
}

impl ArtifactContent {
    /// Returns the exact bytes used for materialization and verification.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Binary(bytes) => bytes,
        }
    }

    /// Consumes the content and returns its exact encoded bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        match self {
            Self::Text(text) => text.into_bytes(),
            Self::Binary(bytes) => bytes,
        }
    }

    /// Consumes known text without decoding binary content.
    ///
    /// # Errors
    ///
    /// Returns [`ArtifactContentTypeError`] when this content is binary.
    pub fn into_text(self) -> Result<String, ArtifactContentTypeError> {
        match self {
            Self::Text(text) => Ok(text),
            Self::Binary(_) => Err(ArtifactContentTypeError),
        }
    }

    /// Returns text without decoding when this content is known UTF-8 text.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Binary(_) => None,
        }
    }

    /// Returns the exact encoded byte length.
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_bytes().len()
    }

    /// Returns whether the encoded content is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_bytes().is_empty()
    }
}

/// A generated file was accessed as text even though its declared content is binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("artifact content is binary, not text")]
pub struct ArtifactContentTypeError;
