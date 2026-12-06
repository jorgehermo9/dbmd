use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    str::FromStr,
};

use dbmd_backends::{Source, SourceConfig, SourceConfigResolveError, SourceValidationError};
use dbmd_core::SourceId;
use dbmd_render::{OkfInputError, OkfKnowledge, OkfVersion, RenderFormat, SourceLayout};
use serde::Deserialize;
use thiserror::Error;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    sources: BTreeMap<String, SourceConfig>,
    #[serde(default)]
    artifact: RawArtifactConfig,
    templates: Option<TemplatesConfig>,
}

#[derive(Debug)]
struct ParsedProject {
    sources: BTreeMap<String, SourceConfig>,
    artifact: ArtifactConfig,
    templates: Option<TemplatesConfig>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawArtifactConfig {
    sources: Option<Vec<String>>,
    profile: Option<String>,
    #[serde(default)]
    format: FormatConfig,
    destination: Option<DestinationConfig>,
}

#[derive(Debug)]
struct ArtifactConfig {
    sources: Option<Vec<String>>,
    profile: Option<String>,
    format: FormatConfig,
    destination: DestinationConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplatesConfig {
    dir: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DestinationConfig {
    file: Option<String>,
    directory: Option<String>,
}

impl DestinationConfig {
    fn parts(self) -> Result<(DestinationShape, String), ConfigError> {
        match (self.file, self.directory) {
            (Some(path), None) => Ok((DestinationShape::File, path)),
            (None, Some(path)) => Ok((DestinationShape::Directory, path)),
            (None, None) => Err(ConfigError::MissingArtifactDestination),
            (Some(_), Some(_)) => Err(ConfigError::ConflictingArtifactDestination),
        }
    }

    fn path(&self) -> Result<&str, ConfigError> {
        match (&self.file, &self.directory) {
            (Some(path), None) | (None, Some(path)) => Ok(path),
            (None, None) => Err(ConfigError::MissingArtifactDestination),
            (Some(_), Some(_)) => Err(ConfigError::ConflictingArtifactDestination),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum FormatConfig {
    Dbmd {
        #[serde(default)]
        source_layout: SourceLayoutConfig,
    },
    Okf {
        version: String,
        metadata: Option<String>,
        content: Option<String>,
    },
}

impl Default for FormatConfig {
    fn default() -> Self {
        Self::Dbmd {
            source_layout: SourceLayoutConfig::Auto,
        }
    }
}

impl FormatConfig {
    fn has_knowledge_inputs(&self) -> bool {
        matches!(
            self,
            Self::Okf {
                metadata: Some(_),
                ..
            } | Self::Okf {
                content: Some(_),
                ..
            }
        )
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum SourceLayoutConfig {
    #[default]
    Auto,
    Nested,
}

impl From<SourceLayoutConfig> for SourceLayout {
    fn from(value: SourceLayoutConfig) -> Self {
        match value {
            SourceLayoutConfig::Auto => Self::Auto,
            SourceLayoutConfig::Nested => Self::Nested,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DestinationShape {
    File,
    Directory,
}

#[derive(Debug)]
pub(super) struct DestinationPaths {
    pub effective: Option<PathBuf>,
    pub canonical: Option<PathBuf>,
    pub canonical_display: Option<PathBuf>,
}

#[derive(Debug)]
pub(super) enum ArtifactPlan {
    DbmdFile {
        destination: DestinationPaths,
        source_layout: SourceLayout,
    },
    DbmdDirectory {
        destination: DestinationPaths,
        source_layout: SourceLayout,
    },
    OkfBundle {
        destination: DestinationPaths,
        version: OkfVersion,
        metadata: Option<PathBuf>,
        content: Option<PathBuf>,
    },
}

impl ArtifactPlan {
    pub const fn shape(&self) -> DestinationShape {
        match self {
            Self::DbmdFile { .. } => DestinationShape::File,
            Self::DbmdDirectory { .. } | Self::OkfBundle { .. } => DestinationShape::Directory,
        }
    }

    /// Binds the resolved format to the knowledge loaded for this plan.
    ///
    /// Native formats ignore `knowledge`; the loader only produces non-empty
    /// knowledge for an OKF plan.
    pub const fn render_format<'a>(&self, knowledge: &'a OkfKnowledge) -> RenderFormat<'a> {
        match self {
            Self::DbmdFile { source_layout, .. } => RenderFormat::DbmdFile {
                source_layout: *source_layout,
            },
            Self::DbmdDirectory { source_layout, .. } => RenderFormat::DbmdDirectory {
                source_layout: *source_layout,
            },
            Self::OkfBundle { version, .. } => RenderFormat::Okf {
                version: *version,
                knowledge,
            },
        }
    }

    /// Returns the source nesting policy; OKF bundles always nest sources.
    pub const fn source_layout(&self) -> SourceLayout {
        match self {
            Self::DbmdFile { source_layout, .. } | Self::DbmdDirectory { source_layout, .. } => {
                *source_layout
            }
            Self::OkfBundle { .. } => SourceLayout::Nested,
        }
    }

    /// Local files and directories the artifact format reads, for the
    /// output module's ownership checks.
    pub fn input_paths(&self) -> Vec<&Path> {
        match self {
            Self::OkfBundle {
                metadata, content, ..
            } => [metadata.as_deref(), content.as_deref()]
                .into_iter()
                .flatten()
                .collect(),
            Self::DbmdFile { .. } | Self::DbmdDirectory { .. } => Vec::new(),
        }
    }

    /// Loads the authored knowledge this plan configures; empty for native
    /// formats and for an OKF bundle without inputs.
    pub fn knowledge(&self) -> Result<OkfKnowledge, OkfInputError> {
        match self {
            Self::OkfBundle {
                metadata, content, ..
            } => OkfKnowledge::load(metadata.as_deref(), content.as_deref()),
            Self::DbmdFile { .. } | Self::DbmdDirectory { .. } => Ok(OkfKnowledge::default()),
        }
    }

    pub fn destination(&self) -> &DestinationPaths {
        match self {
            Self::DbmdFile { destination, .. }
            | Self::DbmdDirectory { destination, .. }
            | Self::OkfBundle { destination, .. } => destination,
        }
    }
}

#[derive(Debug)]
pub(super) struct RenderPlan {
    pub sources: Vec<Source>,
    pub project_root: Option<PathBuf>,
    pub repository_root: Option<PathBuf>,
    pub artifact: ArtifactPlan,
    pub template_root: Option<PathBuf>,
    pub template_display_root: Option<PathBuf>,
    pub profile: String,
    pub required_environment: Vec<String>,
}

#[derive(Debug)]
struct ResolvedProject {
    sources: Vec<Source>,
    project_root: Option<PathBuf>,
    repository_root: Option<PathBuf>,
    artifact: ArtifactPlan,
    template_root: Option<PathBuf>,
    template_display_root: Option<PathBuf>,
    profile: String,
    required_environment: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Overrides {
    pub source_selection: Option<Vec<String>>,
    pub all_sources: bool,
    pub output_path: Option<PathBuf>,
    pub template_root: Option<PathBuf>,
    pub resolve_canonical_output: bool,
}

pub(super) struct DoctorPlan {
    pub render: RenderPlan,
    pub missing_environment: Vec<String>,
    pub missing_output_environment: bool,
    pub missing_template_environment: bool,
    pub missing_source_environment: BTreeMap<String, Vec<String>>,
}

pub(super) fn resolve(
    contents: &str,
    config_path: &Path,
    environment: &BTreeMap<String, String>,
    overrides: Overrides,
) -> Result<RenderPlan, ConfigError> {
    let parsed = parse(contents)?;
    let resolved = resolve_project(parsed, config_path, environment, overrides)?;
    RenderPlan::try_from(resolved)
}

pub(super) fn resolve_canonical_output_display(
    contents: &str,
    config_path: &Path,
) -> Result<PathBuf, ConfigError> {
    let parsed = parse(contents)?;
    let base = config_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let path = parsed.artifact.destination.path()?;
    environment_names(path)?;
    Ok(resolve_path(base, path))
}

pub(super) fn resolve_doctor(
    contents: &str,
    config_path: &Path,
    environment: &BTreeMap<String, String>,
    all_sources: bool,
) -> Result<DoctorPlan, ConfigError> {
    let parsed = parse(contents)?;
    let requirements = environment_requirements(&parsed, all_sources)?;
    let missing_environment = requirements
        .all
        .iter()
        .filter(|name| !environment.contains_key(*name))
        .cloned()
        .collect::<Vec<_>>();
    let mut augmented_environment = environment.clone();
    for name in &missing_environment {
        augmented_environment.insert(name.clone(), "__DBMD_MISSING_ENVIRONMENT__".to_string());
    }
    let render = RenderPlan::try_from(resolve_project(
        parsed,
        config_path,
        &augmented_environment,
        Overrides {
            all_sources,
            resolve_canonical_output: true,
            ..Overrides::default()
        },
    )?)?;
    let missing =
        |names: &BTreeSet<String>| names.iter().any(|name| !environment.contains_key(name));
    let missing_source_environment = requirements
        .by_source
        .into_iter()
        .filter_map(|(source, names)| {
            let missing = names
                .into_iter()
                .filter(|name| !environment.contains_key(name))
                .collect::<Vec<_>>();
            (!missing.is_empty()).then_some((source, missing))
        })
        .collect();
    Ok(DoctorPlan {
        render,
        missing_environment,
        missing_output_environment: missing(&requirements.output),
        missing_template_environment: missing(&requirements.templates),
        missing_source_environment,
    })
}

struct EnvironmentRequirements {
    all: BTreeSet<String>,
    output: BTreeSet<String>,
    templates: BTreeSet<String>,
    by_source: BTreeMap<String, BTreeSet<String>>,
}

fn environment_requirements(
    config: &ParsedProject,
    all_sources: bool,
) -> Result<EnvironmentRequirements, ConfigError> {
    let selection = if all_sources {
        config.sources.keys().cloned().collect::<Vec<_>>()
    } else {
        config
            .artifact
            .sources
            .clone()
            .unwrap_or_else(|| config.sources.keys().cloned().collect())
    };
    let output = environment_names(config.artifact.destination.path()?)?;
    let templates = config
        .templates
        .as_ref()
        .map(|templates| environment_names(&templates.dir))
        .transpose()?
        .unwrap_or_default();
    let mut all = output.union(&templates).cloned().collect::<BTreeSet<_>>();
    let mut by_source = BTreeMap::new();
    for id in selection {
        let Some(source) = config.sources.get(&id) else {
            continue;
        };
        let mut names = BTreeSet::new();
        for value in source.environment_values() {
            names.extend(environment_names(value)?);
        }
        all.extend(names.iter().cloned());
        by_source.insert(id, names);
    }
    Ok(EnvironmentRequirements {
        all,
        output,
        templates,
        by_source,
    })
}

fn environment_names(value: &str) -> Result<BTreeSet<String>, ConfigError> {
    let mut names = BTreeSet::new();
    let mut remaining = value;
    while let Some(start) = remaining.find("${") {
        let after_start = &remaining[start + 2..];
        let end = after_start
            .find('}')
            .ok_or(ConfigError::UnclosedEnvironment)?;
        let name = &after_start[..end];
        if !is_environment_name(name) {
            return Err(ConfigError::InvalidEnvironmentName(name.to_string()));
        }
        names.insert(name.to_string());
        remaining = &after_start[end + 1..];
    }
    Ok(names)
}

fn parse(contents: &str) -> Result<ParsedProject, ConfigError> {
    let raw: RawProject = toml::from_str(contents).map_err(|error| {
        let kind = ConfigParseKind::from_message(error.message());
        let (line, column) = error
            .span()
            .map(|span| line_and_column(contents, span.start))
            .unwrap_or((1, 1));
        ConfigError::Parse { kind, line, column }
    })?;
    let destination = match (raw.artifact.destination, &raw.artifact.format) {
        (Some(destination), _) => destination,
        (None, FormatConfig::Dbmd { .. }) => DestinationConfig {
            file: Some("DATABASE.md".to_string()),
            directory: None,
        },
        (None, FormatConfig::Okf { .. }) => return Err(ConfigError::MissingArtifactDestination),
    };
    Ok(ParsedProject {
        sources: raw.sources,
        artifact: ArtifactConfig {
            sources: raw.artifact.sources,
            profile: raw.artifact.profile,
            format: raw.artifact.format,
            destination,
        },
        templates: raw.templates,
    })
}

fn line_and_column(contents: &str, offset: usize) -> (usize, usize) {
    let mut offset = offset.min(contents.len());
    while !contents.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &contents[..offset];
    let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = before
        .rsplit_once('\n')
        .map_or(before.len(), |(_, current)| current.len())
        + 1;
    (line, column)
}

fn resolve_project(
    config: ParsedProject,
    config_path: &Path,
    environment: &BTreeMap<String, String>,
    overrides: Overrides,
) -> Result<ResolvedProject, ConfigError> {
    if config.sources.is_empty() {
        return Err(ConfigError::NoSources);
    }

    let base = config_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let selection = if overrides.all_sources {
        config.sources.keys().cloned().collect()
    } else {
        overrides
            .source_selection
            .or(config.artifact.sources.clone())
            .unwrap_or_else(|| config.sources.keys().cloned().collect())
    };
    if selection.is_empty() {
        return Err(ConfigError::EmptySelection);
    }

    let mut required_environment = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut sources = Vec::with_capacity(selection.len());
    for selected_id in selection {
        if !seen.insert(selected_id.clone()) {
            return Err(ConfigError::DuplicateSelection(selected_id));
        }
        let source_config = config
            .sources
            .get(&selected_id)
            .ok_or_else(|| ConfigError::UnknownSource(selected_id.clone()))?;
        let source_id = SourceId::from_str(&selected_id)?;
        let source = source_config
            .resolve(source_id, base, |value| {
                expand_environment(value, environment, &mut required_environment)
            })
            .map_err(|error| match error {
                SourceConfigResolveError::Value(error) => error,
                SourceConfigResolveError::Backend(error) => ConfigError::BackendSource(error),
            })?;
        sources.push(source);
    }

    let profile = config
        .artifact
        .profile
        .unwrap_or_else(|| "agent".to_string());
    let (template_root, template_display_root) = match overrides.template_root {
        Some(path) => {
            let path = resolve_path(base, &path.to_string_lossy());
            (Some(path.clone()), Some(path))
        }
        None => match config.templates {
            Some(templates) => (
                Some(resolve_path(
                    base,
                    &expand_environment(&templates.dir, environment, &mut required_environment)?,
                )),
                Some(resolve_path(base, &templates.dir)),
            ),
            None => (None, None),
        },
    };
    let (destination_shape, configured_destination) = config.artifact.destination.parts()?;
    let canonical_output_path = if overrides.output_path.is_none()
        || overrides.resolve_canonical_output
        || config.artifact.format.has_knowledge_inputs()
    {
        Some(resolve_path(
            base,
            &expand_environment(
                &configured_destination,
                environment,
                &mut required_environment,
            )?,
        ))
    } else {
        None
    };
    let canonical_output_display_path = resolve_path(base, &configured_destination);
    let output_path = match overrides.output_path {
        Some(path) => resolve_path(base, &path.to_string_lossy()),
        None => canonical_output_path
            .clone()
            .expect("canonical output is resolved when no override is supplied"),
    };
    let destination = DestinationPaths {
        effective: Some(output_path),
        canonical: canonical_output_path,
        canonical_display: Some(canonical_output_display_path),
    };
    let artifact = match (config.artifact.format, destination_shape) {
        (FormatConfig::Dbmd { source_layout }, DestinationShape::File) => ArtifactPlan::DbmdFile {
            destination,
            source_layout: source_layout.into(),
        },
        (FormatConfig::Dbmd { source_layout }, DestinationShape::Directory) => {
            ArtifactPlan::DbmdDirectory {
                destination,
                source_layout: source_layout.into(),
            }
        }
        (
            FormatConfig::Okf {
                version,
                metadata,
                content,
            },
            DestinationShape::Directory,
        ) => {
            if version != OkfVersion::V0_2.as_str() {
                return Err(ConfigError::UnsupportedFormatVersion {
                    format: "okf",
                    version,
                });
            }
            ArtifactPlan::OkfBundle {
                destination,
                version: OkfVersion::V0_2,
                metadata: resolve_knowledge_path(base, metadata, "metadata")?,
                content: resolve_knowledge_path(base, content, "content")?,
            }
        }
        (FormatConfig::Okf { .. }, DestinationShape::File) => {
            return Err(ConfigError::IncompatibleFormatDestination {
                format: "okf",
                destination: "file",
            });
        }
    };
    Ok(ResolvedProject {
        sources,
        project_root: Some(base.to_path_buf()),
        repository_root: find_repository_root(base),
        artifact,
        template_root,
        template_display_root,
        profile,
        required_environment: required_environment.into_iter().collect(),
    })
}

fn resolve_knowledge_path(
    base: &Path,
    configured: Option<String>,
    field: &'static str,
) -> Result<Option<PathBuf>, ConfigError> {
    configured
        .map(|path| {
            if path.is_empty() {
                return Err(ConfigError::EmptyKnowledgePath(field));
            }
            Ok(resolve_path(base, &path))
        })
        .transpose()
}

impl TryFrom<ResolvedProject> for RenderPlan {
    type Error = ConfigError;

    fn try_from(project: ResolvedProject) -> Result<Self, Self::Error> {
        if project.template_root.is_none() && project.profile != "agent" {
            return Err(ConfigError::UnsupportedProfile(project.profile));
        }
        Ok(Self {
            sources: project.sources,
            project_root: project.project_root,
            repository_root: project.repository_root,
            artifact: project.artifact,
            template_root: project.template_root,
            template_display_root: project.template_display_root,
            profile: project.profile,
            required_environment: project.required_environment,
        })
    }
}

fn find_repository_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|ancestor| std::fs::symlink_metadata(ancestor.join(".git")).is_ok())
        .map(Path::to_path_buf)
}

fn resolve_path(base: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn expand_environment(
    value: &str,
    environment: &BTreeMap<String, String>,
    required: &mut BTreeSet<String>,
) -> Result<String, ConfigError> {
    let mut expanded = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find("${") {
        expanded.push_str(&remaining[..start]);
        let after_start = &remaining[start + 2..];
        let end = after_start
            .find('}')
            .ok_or(ConfigError::UnclosedEnvironment)?;
        let name = &after_start[..end];
        if !is_environment_name(name) {
            return Err(ConfigError::InvalidEnvironmentName(name.to_string()));
        }
        required.insert(name.to_string());
        let replacement = environment
            .get(name)
            .ok_or_else(|| ConfigError::MissingEnvironment(name.to_string()))?;
        expanded.push_str(replacement);
        remaining = &after_start[end + 1..];
    }
    expanded.push_str(remaining);
    Ok(expanded)
}

fn is_environment_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|character| character == '_' || character.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("project configuration has {kind} at line {line}, column {column}")]
    Parse {
        kind: ConfigParseKind,
        line: usize,
        column: usize,
    },
    #[error("project configuration contains no sources")]
    NoSources,
    #[error("artifact source selection cannot be empty")]
    EmptySelection,
    #[error("artifact selects source `{0}` more than once")]
    DuplicateSelection(String),
    #[error("artifact selects unknown source `{0}`")]
    UnknownSource(String),
    #[error("source selection overrides require project configuration")]
    SelectionWithoutConfig,
    #[error(transparent)]
    SourceId(#[from] dbmd_core::SourceIdError),
    #[error(transparent)]
    BackendSource(#[from] SourceValidationError),
    #[error("environment reference is missing a closing brace")]
    UnclosedEnvironment,
    #[error("invalid environment variable name `{0}`")]
    InvalidEnvironmentName(String),
    #[error("required environment variable `{0}` is not set")]
    MissingEnvironment(String),
    #[error("unsupported artifact profile `{0}`")]
    UnsupportedProfile(String),
    #[error("artifact destination must declare exactly one of `file` or `directory`")]
    MissingArtifactDestination,
    #[error("artifact destination cannot declare both `file` and `directory`")]
    ConflictingArtifactDestination,
    #[error("OKF `{0}` path cannot be empty")]
    EmptyKnowledgePath(&'static str),
    #[error("artifact format `{format}` does not support version `{version}`")]
    UnsupportedFormatVersion {
        format: &'static str,
        version: String,
    },
    #[error("artifact format `{format}` does not support a `{destination}` destination")]
    IncompatibleFormatDestination {
        format: &'static str,
        destination: &'static str,
    },
}

/// Credential-safe category for a TOML configuration parse failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigParseKind {
    /// TOML syntax is malformed.
    Syntax,
    /// The configuration contains a field outside the supported schema.
    UnknownField,
    /// A required field is absent.
    MissingField,
    /// A field has the wrong TOML value type.
    InvalidType,
    /// A field is declared more than once.
    DuplicateField,
    /// A value cannot be decoded into its configured enum or constrained type.
    InvalidValue,
}

impl ConfigParseKind {
    fn from_message(message: &str) -> Self {
        if message.starts_with("unknown field") {
            Self::UnknownField
        } else if message.starts_with("missing field") {
            Self::MissingField
        } else if message.starts_with("invalid type") {
            Self::InvalidType
        } else if message.starts_with("duplicate field") || message.starts_with("duplicate key") {
            Self::DuplicateField
        } else if message.starts_with("invalid value") || message.starts_with("unknown variant") {
            Self::InvalidValue
        } else {
            Self::Syntax
        }
    }
}

impl std::fmt::Display for ConfigParseKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Syntax => "invalid TOML syntax",
            Self::UnknownField => "an unknown field",
            Self::MissingField => "a missing required field",
            Self::InvalidType => "an invalid field type",
            Self::DuplicateField => "a duplicate field",
            Self::InvalidValue => "an invalid field value",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::omitted("")]
    #[case::empty_table("[artifact]")]
    #[case::native_format("[artifact]\nformat = { kind = \"dbmd\" }")]
    fn omitted_native_settings_resolve_to_explicit_defaults(#[case] artifact: &str) {
        let config = format!(
            "[sources.zeta]\nbackend = \"sqlite\"\npath = \"zeta.db\"\n\
             [sources.alpha]\nbackend = \"sqlite\"\npath = \"alpha.db\"\n{artifact}"
        );

        let plan = resolve(
            &config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("native artifact defaults should resolve");

        assert!(matches!(plan.artifact, ArtifactPlan::DbmdFile { .. }));
        assert_eq!(plan.artifact.source_layout(), SourceLayout::Auto);
        assert_eq!(plan.profile, "agent");
        assert_eq!(
            plan.artifact.destination().canonical.as_deref(),
            Some(Path::new("/project/DATABASE.md"))
        );
        assert_eq!(
            plan.sources
                .iter()
                .map(|source| source.id().as_str())
                .collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
    }

    #[test]
    fn explicit_source_order_survives_default_artifact_settings() {
        let config = "[sources.zeta]\nbackend = \"sqlite\"\npath = \"zeta.db\"\n\
            [sources.alpha]\nbackend = \"sqlite\"\npath = \"alpha.db\"\n\
            [artifact]\nsources = [\"zeta\", \"alpha\"]";
        let plan = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("explicit selection with native defaults should resolve");
        assert_eq!(
            plan.sources
                .iter()
                .map(|source| source.id().as_str())
                .collect::<Vec<_>>(),
            ["zeta", "alpha"]
        );
    }

    #[rstest]
    #[case::file("file", DestinationShape::File)]
    #[case::directory("directory", DestinationShape::Directory)]
    fn omitted_format_preserves_explicit_destination(
        #[case] key: &str,
        #[case] shape: DestinationShape,
    ) {
        let config = format!(
            "[sources.app]\nbackend = \"sqlite\"\npath = \"app.db\"\n\
            [artifact]\ndestination = {{ {key} = \"custom\" }}"
        );
        let plan = resolve(
            &config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("explicit destination should select native dbmd");
        assert_eq!(plan.artifact.shape(), shape);
        assert_eq!(
            plan.artifact.destination().canonical.as_deref(),
            Some(Path::new("/project/custom"))
        );
        assert!(!matches!(plan.artifact, ArtifactPlan::OkfBundle { .. }));
    }

    #[test]
    fn okf_has_no_implicit_destination() {
        assert!(matches!(
            resolve_artifact_error("format = { kind = \"okf\", version = \"0.2\" }"),
            ConfigError::MissingArtifactDestination
        ));
    }

    #[rstest]
    #[case::unknown_kind("format = { kind = \"unknown\" }")]
    #[case::empty_format("format = {}")]
    #[case::scalar_format("format = \"\"")]
    #[case::wrong_type("format = 42")]
    #[case::typo("formta = { kind = \"dbmd\" }")]
    fn explicit_invalid_format_never_uses_defaults(#[case] artifact: &str) {
        assert!(matches!(
            resolve_artifact_error(artifact),
            ConfigError::Parse { .. }
        ));
    }

    #[test]
    fn okf_knowledge_paths_are_literal_and_config_relative() {
        let config = "[sources.app]\nbackend = \"sqlite\"\npath = \"app.db\"\n\
            [artifact]\ndestination = { directory = \"knowledge\" }\n\
            format = { kind = \"okf\", version = \"0.2\", metadata = \"${LITERAL}.toml\", content = \"authored\" }";

        let plan = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("authored knowledge paths should resolve without environment expansion");

        let ArtifactPlan::OkfBundle {
            metadata, content, ..
        } = plan.artifact
        else {
            panic!("explicit OKF format should resolve to an OKF bundle");
        };
        assert_eq!(metadata, Some(PathBuf::from("/project/${LITERAL}.toml")));
        assert_eq!(content, Some(PathBuf::from("/project/authored")));
        assert!(plan.required_environment.is_empty());
    }

    #[rstest]
    #[case::metadata("metadata")]
    #[case::content("content")]
    fn rejects_empty_okf_knowledge_paths(#[case] field: &'static str) {
        let artifact = format!("format = {{ kind = \"okf\", version = \"0.2\", {field} = \"\" }}\ndestination = {{ directory = \"knowledge\" }}");
        assert!(
            matches!(resolve_artifact_error(&artifact), ConfigError::EmptyKnowledgePath(name) if name == field)
        );
    }

    #[test]
    fn expands_multiple_environment_references_without_shell_semantics() {
        let environment = BTreeMap::from([
            ("ROOT".to_string(), "/data".to_string()),
            ("NAME".to_string(), "app".to_string()),
        ]);

        let result = expand_environment("${ROOT}/${NAME}.db", &environment, &mut BTreeSet::new());

        assert_eq!(
            result.expect("valid environment references should expand"),
            "/data/app.db"
        );
    }

    #[test]
    fn preserves_explicit_named_source_selection_order() {
        let config = r#"
[sources.zeta]
backend = "sqlite"
path = "zeta.db"

[sources.alpha]
backend = "sqlite"
path = "alpha.db"

[artifact]
sources = ["zeta", "alpha"]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"#;

        let plan = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("selection should resolve");

        assert_eq!(
            plan.sources
                .iter()
                .map(|source| source.id().as_str())
                .collect::<Vec<_>>(),
            ["zeta", "alpha"]
        );
    }

    #[test]
    fn sorts_all_sources_by_stable_id_when_selection_is_omitted() {
        let config = r#"
[sources.zeta]
backend = "sqlite"
path = "zeta.db"

[sources.alpha]
backend = "sqlite"
path = "alpha.db"

[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"#;

        let plan = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("default selection should resolve");

        assert_eq!(
            plan.sources
                .iter()
                .map(|source| source.id().as_str())
                .collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
    }

    #[test]
    fn rejects_a_missing_required_environment_variable() {
        let config = r#"
[sources.app]
backend = "sqlite"
path = "${DATABASE_PATH}"

[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"#;

        let error = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect_err("unresolved environment reference should fail");

        assert!(matches!(
            error,
            ConfigError::MissingEnvironment(name) if name == "DATABASE_PATH"
        ));
    }

    #[test]
    fn resolves_mixed_backend_sources_without_exposing_postgres_credentials() {
        let config = r#"
[sources.local]
backend = "sqlite"
path = "local.db"

[sources.production]
backend = "postgres"
url = "${DATABASE_URL}"
display_name = "Production"

[artifact]
sources = ["production", "local"]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"#;
        let environment = BTreeMap::from([(
            "DATABASE_URL".to_string(),
            "postgres://secret:password@database/app".to_string(),
        )]);

        let plan = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &environment,
            Overrides::default(),
        )
        .expect("both concrete backends should resolve");

        assert_eq!(
            plan.sources
                .iter()
                .map(|source| source.id().as_str())
                .collect::<Vec<_>>(),
            ["production", "local"]
        );
        assert!(matches!(
            &plan.sources[0],
            dbmd_backends::Source::Postgres(_)
        ));
        assert!(!format!("{:?}", plan.sources[0]).contains("password"));
    }

    fn selection_error(selection: Vec<String>) -> ConfigError {
        let config = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[sources."bad/id"]
backend = "sqlite"
path = "bad.db"

[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"#;

        resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides {
                source_selection: Some(selection),
                ..Overrides::default()
            },
        )
        .expect_err("invalid selection should fail")
    }

    #[test]
    fn rejects_an_explicit_empty_source_selection() {
        assert!(matches!(
            selection_error(Vec::new()),
            ConfigError::EmptySelection
        ));
    }

    #[test]
    fn rejects_a_duplicate_source_selection_with_the_duplicate_identity() {
        assert!(matches!(
            selection_error(vec!["app".into(), "app".into()]),
            ConfigError::DuplicateSelection(id) if id == "app"
        ));
    }

    #[test]
    fn rejects_an_unknown_selected_source_with_the_requested_identity() {
        assert!(matches!(
            selection_error(vec!["missing".into()]),
            ConfigError::UnknownSource(id) if id == "missing"
        ));
    }

    #[test]
    fn rejects_a_path_like_source_identity_before_backend_resolution() {
        assert!(matches!(
            selection_error(vec!["bad/id".into()]),
            ConfigError::SourceId(_)
        ));
    }

    #[test]
    fn resolves_cli_output_and_template_overrides_against_the_config_directory() {
        let config = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
[templates]
dir = "configured-templates"
"#;

        let plan = resolve(
            config,
            Path::new("/project/config/dbmd.toml"),
            &BTreeMap::new(),
            Overrides {
                output_path: Some("alternate/DB.md".into()),
                template_root: Some("one-off-templates".into()),
                ..Overrides::default()
            },
        )
        .expect("CLI paths should resolve");

        assert_eq!(
            plan.artifact.destination().effective.as_deref(),
            Some(Path::new("/project/config/alternate/DB.md"))
        );
        assert_eq!(
            plan.template_root.as_deref(),
            Some(Path::new("/project/config/one-off-templates"))
        );
    }

    fn assert_parse_failure(contents: &str, expected_kind: ConfigParseKind) {
        let error = resolve(
            contents,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect_err("invalid configuration should fail");
        let ConfigError::Parse { kind, line, column } = error else {
            panic!("expected parse error, got {error}");
        };
        assert_eq!(kind, expected_kind);
        assert!(line > 0);
        assert!(column > 0);
        assert!(!format!("{error}").contains("sentinel-secret"));
    }

    macro_rules! config_parse_cases {
        ($($name:ident: $contents:expr => $kind:expr;)+) => {
            $(
                #[test]
                fn $name() {
                    assert_parse_failure($contents, $kind);
                }
            )+
        };
    }

    config_parse_cases! {
        classifies_invalid_toml_syntax: "this is not = valid toml" => ConfigParseKind::Syntax;
        classifies_unknown_configuration_field: r#"
[sources.app]
backend = "sqlite"
path = "app.db"
password = "sentinel-secret"
[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"# => ConfigParseKind::UnknownField;
        classifies_missing_required_configuration_field: r#"
[sources.app]
backend = "sqlite"
[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"# => ConfigParseKind::MissingField;
        classifies_invalid_configuration_field_type: r#"
[sources.app]
backend = "sqlite"
path = 7
[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"# => ConfigParseKind::InvalidType;
        classifies_duplicate_configuration_field: r#"
[sources.app]
backend = "sqlite"
path = "app.db"
path = "other.db"
[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"# => ConfigParseKind::DuplicateField;
        classifies_invalid_configuration_value: r#"
[sources.app]
backend = "sqlite"
path = "app.db"
[artifact]
format = { kind = "archive" }
destination = { file = "DATABASE.md" }
"# => ConfigParseKind::InvalidValue;
    }

    fn assert_invalid_environment_reference(value: &str) {
        let config = format!(
            r#"
[sources.app]
backend = "sqlite"
path = "{value}"

[artifact]
format = {{ kind = "dbmd", source_layout = "auto" }}
destination = {{ file = "DATABASE.md" }}
"#
        );
        let error = resolve(
            &config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect_err("malformed environment reference should fail");

        assert!(
            matches!(
                error,
                ConfigError::UnclosedEnvironment | ConfigError::InvalidEnvironmentName(_)
            ),
            "{error}"
        );
    }

    macro_rules! invalid_environment_cases {
        ($($name:ident: $value:literal;)+) => {
            $(
                #[test]
                fn $name() {
                    assert_invalid_environment_reference($value);
                }
            )+
        };
    }

    invalid_environment_cases! {
        rejects_unclosed_environment_reference: "${DATABASE_PATH";
        rejects_empty_environment_name: "${}";
        rejects_environment_name_with_numeric_prefix: "${1DATABASE_PATH}";
        rejects_environment_name_with_punctuation: "${DATABASE-PATH}";
    }

    #[test]
    fn embedded_templates_reject_profiles_the_binary_does_not_provide() {
        let config = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
profile = "human"
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
"#;

        let error = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect_err("unavailable embedded profile should fail locally");

        assert!(matches!(
            error,
            ConfigError::UnsupportedProfile(profile) if profile == "human"
        ));
    }

    fn resolve_artifact_error(artifact: &str) -> ConfigError {
        let config = format!(
            r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
{artifact}
"#
        );
        resolve(
            &config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect_err("invalid artifact contract should fail")
    }

    #[test]
    fn resolves_okf_v02_only_as_a_directory_bundle() {
        let config = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
format = { kind = "okf", version = "0.2" }
destination = { directory = "database.okf" }
"#;

        let plan = resolve(
            config,
            Path::new("/project/dbmd.toml"),
            &BTreeMap::new(),
            Overrides::default(),
        )
        .expect("supported OKF bundle should resolve");

        assert!(matches!(
            plan.artifact,
            ArtifactPlan::OkfBundle {
                version: OkfVersion::V0_2,
                ..
            }
        ));
    }

    #[test]
    fn rejects_okf_file_destinations_before_database_work() {
        let error = resolve_artifact_error(
            r#"format = { kind = "okf", version = "0.2" }
destination = { file = "DATABASE.md" }"#,
        );

        assert!(matches!(
            error,
            ConfigError::IncompatibleFormatDestination {
                format: "okf",
                destination: "file"
            }
        ));
    }

    #[test]
    fn rejects_unsupported_okf_versions_before_database_work() {
        let error = resolve_artifact_error(
            r#"format = { kind = "okf", version = "9.9" }
destination = { directory = "database.okf" }"#,
        );

        assert!(matches!(
            error,
            ConfigError::UnsupportedFormatVersion {
                format: "okf",
                version
            } if version == "9.9"
        ));
    }

    #[test]
    fn rejects_a_missing_okf_version() {
        let base = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
FORMAT
destination = { directory = "database.okf" }
"#;
        assert_parse_failure(
            &base.replace("FORMAT", "format = { kind = \"okf\" }"),
            ConfigParseKind::MissingField,
        );
    }

    #[test]
    fn rejects_a_version_on_the_unversioned_native_format() {
        let base = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
FORMAT
destination = { directory = "database" }
"#;
        assert_parse_failure(
            &base.replace("FORMAT", "format = { kind = \"dbmd\", version = \"0.2\" }"),
            ConfigParseKind::UnknownField,
        );
    }

    #[test]
    fn rejects_native_source_layout_on_okf() {
        let base = r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[artifact]
FORMAT
destination = { directory = "database.okf" }
"#;
        assert_parse_failure(
            &base.replace(
                "FORMAT",
                "format = { kind = \"okf\", version = \"0.2\", source_layout = \"nested\" }",
            ),
            ConfigParseKind::UnknownField,
        );
    }

    #[test]
    fn rejects_a_destination_with_both_physical_shapes() {
        assert!(matches!(
            resolve_artifact_error(
                r#"format = { kind = "dbmd" }
destination = { file = "DATABASE.md", directory = "database" }"#
            ),
            ConfigError::ConflictingArtifactDestination
        ));
    }

    #[test]
    fn rejects_a_destination_without_a_physical_shape() {
        assert!(matches!(
            resolve_artifact_error(
                r#"format = { kind = "dbmd" }
destination = {}"#
            ),
            ConfigError::MissingArtifactDestination
        ));
    }

    #[test]
    fn legacy_output_configuration_is_not_accepted() {
        assert_parse_failure(
            r#"
[sources.app]
backend = "sqlite"
path = "app.db"

[output]
path = "DATABASE.md"
"#,
            ConfigParseKind::UnknownField,
        );
    }
}
