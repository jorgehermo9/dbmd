//! Machine-specific values hidden from snapshots and rejected in artifacts.

use std::{collections::BTreeMap, path::Path};

/// Temporary paths and environment values, each with a stable placeholder.
#[derive(Debug, Clone)]
pub struct Redactions {
    values: Vec<(String, String)>,
}

impl Redactions {
    /// Redacts `project_root` (and its canonical spelling) as `[PROJECT]` and
    /// every non-empty environment value as `[env:NAME]`.
    #[must_use]
    pub fn new(project_root: &Path, environment: &BTreeMap<String, String>) -> Self {
        let mut values = vec![(
            project_root.to_string_lossy().into_owned(),
            "[PROJECT]".to_owned(),
        )];
        if let Ok(canonical) = project_root.canonicalize() {
            values.push((
                canonical.to_string_lossy().into_owned(),
                "[PROJECT]".to_owned(),
            ));
        }
        values.extend(
            environment
                .iter()
                .filter(|(_, value)| !value.is_empty())
                .map(|(name, value)| (value.clone(), format!("[env:{name}]"))),
        );
        // Longest first, so `/private/var/...` never leaves a `/private`
        // prefix behind and nested values redact as a whole.
        values.sort_by(|left, right| right.0.len().cmp(&left.0.len()).then(left.cmp(right)));
        values.dedup_by(|left, right| left.0 == right.0);
        Self { values }
    }

    /// Returns `text` with every value replaced by its placeholder.
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        self.values
            .iter()
            .fold(text.to_owned(), |text, (value, placeholder)| {
                text.replace(value.as_str(), placeholder)
            })
    }

    /// Returns the raw values that must never leak into an artifact.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(|(value, _)| value.as_str())
    }

    /// Returns insta settings, derived from the current ones, whose filters
    /// apply these redactions to every snapshot.
    #[must_use]
    pub fn settings(&self) -> insta::Settings {
        let mut settings = insta::Settings::clone_current();
        for (value, placeholder) in &self.values {
            settings.add_filter(&escape_regex(value), placeholder.as_str());
        }
        settings
    }
}

fn escape_regex(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_values_redact_before_their_prefixes() {
        let environment = BTreeMap::from([
            ("SHORT".to_owned(), "/srv".to_owned()),
            ("LONG".to_owned(), "/srv/db (1).sqlite".to_owned()),
        ]);
        let redactions = Redactions::new(Path::new("/tmp/project"), &environment);

        assert_eq!(
            redactions.apply("/tmp/project/a /srv/db (1).sqlite /srv/x"),
            "[PROJECT]/a [env:LONG] [env:SHORT]/x"
        );
    }

    #[test]
    fn snapshot_filters_match_literally() {
        let environment = BTreeMap::from([("URL".to_owned(), "a.b+c(d)".to_owned())]);
        let redactions = Redactions::new(Path::new("/tmp/p"), &environment);

        redactions.settings().bind(|| {
            insta::assert_snapshot!("a.b+c(d) axb+c(d)", @"[env:URL] axb+c(d)");
        });
    }
}
