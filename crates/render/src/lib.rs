//! Presentation context and deterministic artifact rendering.

mod artifact;
mod context;

pub use artifact::{
    ArtifactContent, ArtifactContentTypeError, ArtifactPath, ArtifactPathError, RenderedArtifact,
};
pub use context::{
    code_block, inline_code, object_file_name, text, ConceptType, RenderContext, RenderObject,
    RenderSource, RenderSourceBuilder,
};

use std::{fs, path::Path, path::PathBuf};

use minijinja::{context, Environment, UndefinedBehavior};
use thiserror::Error;

/// Whether source sections/directories are omitted when only one source exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceLayout {
    /// Add source nesting only when multiple sources are selected.
    #[default]
    Auto,
    /// Always add an explicit source section or directory.
    Nested,
}

/// Exact Open Knowledge Format contract implemented by dbmd.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OkfVersion {
    /// OKF v0.2 as pinned by dbmd's product specification.
    V0_2,
}

impl OkfVersion {
    /// Returns the external OKF version spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V0_2 => "0.2",
        }
    }

    /// Returns the immutable upstream specification revision implemented by dbmd.
    #[must_use]
    pub const fn specification_revision(self) -> &'static str {
        match self {
            Self::V0_2 => "62432a095456147ee71e70ac6e4dc0d2dea3ac30",
        }
    }
}

/// A fully resolved format and physical shape accepted by the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderFormat {
    /// Native dbmd Markdown assembled into one file.
    DbmdFile { source_layout: SourceLayout },
    /// Native dbmd Markdown assembled into an object-oriented directory.
    DbmdDirectory { source_layout: SourceLayout },
    /// An OKF directory bundle for an exact supported version.
    Okf(OkfVersion),
}

impl Default for RenderFormat {
    fn default() -> Self {
        Self::DbmdFile {
            source_layout: SourceLayout::Auto,
        }
    }
}

impl RenderFormat {
    /// Returns the source nesting policy required by this resolved format.
    #[must_use]
    pub const fn source_layout(self) -> SourceLayout {
        match self {
            Self::DbmdFile { source_layout } | Self::DbmdDirectory { source_layout } => {
                source_layout
            }
            Self::Okf(_) => SourceLayout::Nested,
        }
    }
}

/// One file in the complete embedded template set.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct TemplateFile {
    /// Path relative to one profile directory.
    pub relative_path: &'static str,
    /// Internal renderer entrypoint name.
    pub template_name: &'static str,
    /// Editable template source.
    pub contents: &'static str,
}

impl TemplateFile {
    /// Declares one embedded/custom-profile template entry.
    #[must_use]
    pub const fn new(
        relative_path: &'static str,
        template_name: &'static str,
        contents: &'static str,
    ) -> Self {
        Self {
            relative_path,
            template_name,
            contents,
        }
    }
}

/// Returns the complete built-in profile template set.
#[must_use]
pub fn embedded_template_files() -> &'static [TemplateFile] {
    const FILES: &[TemplateFile] = &[
        TemplateFile::new(
            "single_file/database.md.j2",
            "database.md.j2",
            include_str!("../templates/database.md.j2"),
        ),
        TemplateFile::new(
            "directory/enum.md.j2",
            "enum.md.j2",
            include_str!("../templates/enum.md.j2"),
        ),
        TemplateFile::new(
            "directory/table.md.j2",
            "table.md.j2",
            include_str!("../templates/table.md.j2"),
        ),
        TemplateFile::new(
            "directory/view.md.j2",
            "view.md.j2",
            include_str!("../templates/view.md.j2"),
        ),
        TemplateFile::new(
            "directory/trigger.md.j2",
            "trigger.md.j2",
            include_str!("../templates/trigger.md.j2"),
        ),
        TemplateFile::new(
            "directory/function.md.j2",
            "function.md.j2",
            include_str!("../templates/function.md.j2"),
        ),
        TemplateFile::new(
            "directory/root.md.j2",
            "directory_root.md.j2",
            include_str!("../templates/directory_root.md.j2"),
        ),
    ];
    FILES
}

/// Strict renderer backed by either the embedded or one complete custom template set.
pub struct Renderer {
    env: Environment<'static>,
}

impl Renderer {
    /// Compiles the built-in template set with strict undefined behavior.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] when an embedded template cannot compile.
    pub fn embedded(backend_templates: &[TemplateFile]) -> Result<Self, RenderError> {
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        for file in embedded_template_files() {
            env.add_template(file.template_name, file.contents)?;
        }
        for file in backend_templates {
            env.add_template(file.template_name, file.contents)?;
        }
        Ok(Self { env })
    }

    /// Loads and compiles a complete custom profile from `root/profile`.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] when the profile name is unsafe, a required file
    /// cannot be read, or a template cannot compile.
    pub fn from_template_root(
        root: &Path,
        profile: &str,
        backend_templates: &[TemplateFile],
    ) -> Result<Self, RenderError> {
        if profile.is_empty()
            || !profile.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '_' | '-')
            })
        {
            return Err(RenderError::InvalidProfile(profile.to_string()));
        }
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::Strict);
        for file in embedded_template_files() {
            let path = root.join(profile).join(file.relative_path);
            let contents =
                fs::read_to_string(&path).map_err(|source| RenderError::ReadTemplate {
                    path: path.clone(),
                    source,
                })?;
            env.add_template_owned(file.template_name, contents)?;
        }
        for file in backend_templates {
            let path = root.join(profile).join(file.relative_path);
            let contents =
                fs::read_to_string(&path).map_err(|source| RenderError::ReadTemplate {
                    path: path.clone(),
                    source,
                })?;
            env.add_template_owned(file.template_name, contents)?;
        }
        Ok(Self { env })
    }

    /// Renders an ordered database context into one in-memory artifact.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] when template loading or execution fails.
    pub fn render(&self, context: &RenderContext) -> Result<RenderedArtifact, RenderError> {
        self.render_with_format(context, RenderFormat::default())
    }

    /// Renders an ordered database context using one resolved format contract.
    ///
    /// # Errors
    ///
    /// Returns [`RenderError`] when a template fails or a generated artifact
    /// path violates the relative-path invariant.
    pub fn render_with_format(
        &self,
        render_context: &RenderContext,
        format: RenderFormat,
    ) -> Result<RenderedArtifact, RenderError> {
        let source_layout = format.source_layout();
        let nested = source_layout == SourceLayout::Nested
            || (source_layout == SourceLayout::Auto && render_context.sources().len() > 1);
        if render_context
            .sources()
            .iter()
            .any(|source| source.nested() != nested)
        {
            return Err(RenderError::InconsistentSourceLayout);
        }
        match format {
            RenderFormat::DbmdFile { .. } => {
                let template = self.env.get_template("database.md.j2")?;
                let markdown = template.render(context! { context => render_context })?;
                Ok(RenderedArtifact::File(ArtifactContent::Text(markdown)))
            }
            RenderFormat::DbmdDirectory { .. } => {
                self.render_directory(render_context, nested, None)
            }
            RenderFormat::Okf(version) => {
                self.render_directory(render_context, true, Some(version))
            }
        }
    }

    fn render_directory(
        &self,
        context: &RenderContext,
        nested: bool,
        okf_version: Option<OkfVersion>,
    ) -> Result<RenderedArtifact, RenderError> {
        use std::{collections::BTreeMap, str::FromStr};

        use serde::Serialize;

        #[derive(Serialize)]
        struct SourceLink<'a> {
            id: &'a str,
            name: &'a str,
            backend: &'a str,
            path: String,
        }

        let mut files = BTreeMap::new();
        if nested {
            let links = context
                .sources()
                .iter()
                .map(|source| SourceLink {
                    id: source.id(),
                    name: source.name(),
                    backend: source.backend(),
                    path: format!("{}/index.md", source.id()),
                })
                .collect::<Vec<_>>();
            let mut root = self
                .env
                .get_template("directory_root.md.j2")?
                .render(context! { sources => links })?;
            if let Some(version) = okf_version {
                root = format!(
                    "---\nokf_version: {}\n---\n\n{root}",
                    yaml_string(version.as_str())
                );
            }
            insert_artifact(&mut files, ArtifactPath::from_str("index.md")?, root)?;
            for source in context.sources() {
                self.render_source_directory(
                    &mut files,
                    source,
                    Some(source.id()),
                    okf_version.is_some(),
                )?;
            }
        } else if let Some(source) = context.sources().first() {
            self.render_source_directory(&mut files, source, None, false)?;
        }
        Ok(RenderedArtifact::Directory(files))
    }

    fn render_source_directory(
        &self,
        files: &mut std::collections::BTreeMap<ArtifactPath, ArtifactContent>,
        source: &crate::context::RenderSource,
        prefix: Option<&str>,
        okf: bool,
    ) -> Result<(), RenderError> {
        let source_index = self
            .env
            .get_template(source.directory_template())?
            .render(context! { source => source })?;
        let index_path = prefix.map_or_else(
            || "index.md".to_string(),
            |prefix| format!("{prefix}/index.md"),
        );
        insert_artifact(files, index_path.parse()?, source_index)?;

        for object in source.objects() {
            let path = artifact_object_path(prefix, object.relative_path())?;
            let mut markdown = self.env.get_template(object.template())?.render(context! {
                source => source,
                object => object.data(),
                heading => "#",
                detail_heading => "##",
            })?;
            if okf {
                if !path.as_str().ends_with(".md") {
                    return Err(RenderError::InvalidOkfConceptPath(
                        path.as_str().to_string(),
                    ));
                }
                if matches!(
                    path.as_str().rsplit('/').next(),
                    Some("index.md" | "log.md")
                ) {
                    return Err(RenderError::ReservedOkfPath(path.as_str().to_string()));
                }
                markdown = format!(
                    "---\ntype: {}\n---\n\n{markdown}",
                    yaml_string(object.concept_type())
                );
            }
            insert_artifact(files, path, markdown)?;
        }
        Ok(())
    }
}

fn insert_artifact(
    files: &mut std::collections::BTreeMap<ArtifactPath, ArtifactContent>,
    path: ArtifactPath,
    contents: String,
) -> Result<(), RenderError> {
    use std::collections::btree_map::Entry;

    match files.entry(path) {
        Entry::Vacant(entry) => {
            entry.insert(ArtifactContent::Text(contents));
            Ok(())
        }
        Entry::Occupied(entry) => Err(RenderError::DuplicateArtifactPath(
            entry.key().as_str().to_string(),
        )),
    }
}

fn yaml_string(value: &str) -> String {
    serde_json::to_string(value)
        .expect("serializing a string as a YAML-compatible scalar cannot fail")
}

fn artifact_object_path(
    prefix: Option<&str>,
    relative_path: &str,
) -> Result<ArtifactPath, ArtifactPathError> {
    prefix
        .map_or_else(
            || relative_path.to_string(),
            |prefix| format!("{prefix}/{relative_path}"),
        )
        .parse()
}

/// Why a database context could not be rendered.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RenderError {
    /// A required custom template could not be read.
    #[error("failed to read required template `{path}`")]
    ReadTemplate {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A profile name could escape or ambiguously address a template root.
    #[error("invalid template profile `{0}`")]
    InvalidProfile(String),
    /// Template compilation or execution failed.
    #[error("template error: {0}")]
    Template(#[from] minijinja::Error),
    /// Backend-prepared source headings do not match the selected source layout.
    #[error("render context source nesting does not match the selected source layout")]
    InconsistentSourceLayout,
    /// Two backend declarations resolve to the same artifact path.
    #[error("render manifest declares artifact path `{0}` more than once")]
    DuplicateArtifactPath(String),
    /// A backend object attempted to use a non-Markdown OKF concept path.
    #[error("artifact concept path `{0}` must end in `.md` for OKF")]
    InvalidOkfConceptPath(String),
    /// A backend object attempted to use a filename reserved by OKF.
    #[error("artifact concept path `{0}` is reserved by OKF")]
    ReservedOkfPath(String),
    /// A generated directory entry was not a safe relative path.
    #[error(transparent)]
    ArtifactPath(#[from] ArtifactPathError),
}
