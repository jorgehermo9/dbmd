//! Golden update policy and diagnostic normalization.

use std::{error::Error, fmt::Write as _, path::Path};

/// Whether goldens are compared or rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateMode {
    /// Fail on any difference. CI always checks.
    Check,
    /// Rewrite goldens to the observed output for review through `git diff`.
    Update,
}

impl UpdateMode {
    /// Reads the mode from `variable`; only the value `always` updates.
    #[must_use]
    pub fn from_env(variable: &str) -> Self {
        if std::env::var(variable).as_deref() == Ok("always") {
            Self::Update
        } else {
            Self::Check
        }
    }
}

/// Replaces machine-specific values in diagnostics with stable placeholders.
#[derive(Debug, Clone)]
pub struct Normalizer {
    replacements: Vec<(String, &'static str)>,
}

impl Normalizer {
    /// Normalizes `project_root` and its canonical spelling to `[PROJECT]`.
    #[must_use]
    pub fn for_project(project_root: &Path) -> Self {
        let mut roots = vec![project_root.to_string_lossy().into_owned()];
        if let Ok(canonical) = project_root.canonicalize() {
            roots.push(canonical.to_string_lossy().into_owned());
        }
        // Replace the longest spelling first so `/private/var/...` never
        // leaves a `/private` prefix behind on macOS.
        roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
        roots.dedup();
        Self {
            replacements: roots.into_iter().map(|root| (root, "[PROJECT]")).collect(),
        }
    }

    /// Returns `text` with every machine-specific value replaced.
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        self.replacements
            .iter()
            .fold(text.to_owned(), |text, (value, placeholder)| {
                text.replace(value.as_str(), placeholder)
            })
    }

    /// Returns the raw values this normalizer hides.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        self.replacements.iter().map(|(value, _)| value.as_str())
    }
}

/// Formats an error and its complete source chain, one cause per line.
#[must_use]
pub fn error_chain(error: &dyn Error) -> String {
    let mut text = format!("error: {error}\n");
    let mut source = error.source();
    while let Some(cause) = source {
        let _ = writeln!(text, "caused by: {cause}");
        source = cause.source();
    }
    text
}
