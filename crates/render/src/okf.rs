//! OKF knowledge: the authored-input model, its bounded loading from disk, and
//! bundle assembly. Catalogs and project filesystem policy stay with their
//! owners.

mod inputs;

pub use inputs::OkfInputError;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Deserializer, Serialize};
use serde_yaml_ng::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

use crate::{
    ArtifactContent, ArtifactPath, OkfVersion, RenderContext, RenderError, RenderedArtifact,
    Renderer,
};

/// Committed metadata overlays, addressed by source ID and OKF concept ID.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OkfMetadata {
    defaults: Metadata,
    sources: BTreeMap<String, Metadata>,
    concepts: BTreeMap<String, ConceptOverride>,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct ConceptOverride {
    content_sha256: Option<String>,
    #[serde(flatten)]
    metadata: Metadata,
}

/// Prepared, validated authored inputs for an OKF bundle.
#[derive(Debug, Clone, Default)]
pub struct OkfKnowledge {
    metadata: OkfMetadata,
    files: BTreeMap<ArtifactPath, ArtifactContent>,
}

impl OkfKnowledge {
    /// Validates authored metadata, concept documents, logs, and assets.
    ///
    /// # Errors
    /// Returns a field/path diagnostic when an input violates its OKF contract.
    pub fn new(
        metadata: OkfMetadata,
        files: BTreeMap<ArtifactPath, ArtifactContent>,
    ) -> Result<Self, OkfError> {
        metadata.defaults.validate("defaults")?;
        reject_unbound_events(&metadata.defaults, "defaults")?;
        for (source, fields) in &metadata.sources {
            if source.is_empty()
                || !source
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            {
                return Err(invalid("sources", "expected a source ID"));
            }
            fields.validate(&format!("sources.{source}"))?;
            reject_unbound_events(fields, &format!("sources.{source}"))?;
        }
        for (id, entry) in &metadata.concepts {
            concept_path(id)?;
            entry.metadata.validate(id)?;
            let has_events = entry
                .metadata
                .verified
                .as_ref()
                .is_some_and(|events| !events.is_empty())
                || entry
                    .metadata
                    .generated
                    .as_ref()
                    .is_some_and(|event| event.at.is_some());
            if has_events && entry.content_sha256.is_none() {
                return Err(invalid(
                    id,
                    "generated.at and verified require a content_sha256 binding",
                ));
            }
            if let Some(digest) = &entry.content_sha256 {
                if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err(invalid(
                        id,
                        "content_sha256 must contain 64 hexadecimal characters",
                    ));
                }
            }
        }
        for (path, content) in &files {
            match path.as_str().rsplit('/').next() {
                Some("index.md") => {
                    return Err(invalid(
                        path.as_str(),
                        "index.md is generated from the complete bundle inventory",
                    ))
                }
                Some("log.md") => validate_log(
                    path.as_str(),
                    content
                        .as_text()
                        .ok_or_else(|| invalid(path.as_str(), "log must be UTF-8 text"))?,
                )?,
                _ if path.as_str().ends_with(".md") => {
                    let document = Document::parse(
                        path.as_str(),
                        content
                            .as_text()
                            .ok_or_else(|| invalid(path.as_str(), "concept must be UTF-8 text"))?,
                    )?;
                    document.validate(path.as_str())?;
                }
                _ => {}
            }
        }
        Ok(Self { metadata, files })
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct Metadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resource: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sources: Vec<Provenance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_window: Option<UsageWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generated: Option<Generation>,
    #[serde(
        default,
        deserialize_with = "verification_events",
        skip_serializing_if = "Option::is_none"
    )]
    verified: Option<Vec<Verification>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stale_after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parameters: Option<Vec<Parameter>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    computation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    executor: Option<Executor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attester: Option<ResourceReference>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Provenance {
    resource: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_modified: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_window: Option<UsageWindow>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct UsageWindow {
    from: String,
    to: String,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Generation {
    by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Verification {
    by: String,
    at: String,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Draft,
    Stable,
    Deprecated,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Parameter {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    required: bool,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Executor {
    resource: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    receipt: Vec<String>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct ResourceReference {
    resource: String,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

fn verification_events<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Verification>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Events {
        One(Verification),
        Many(Vec<Verification>),
    }
    Ok(Some(match Events::deserialize(deserializer)? {
        Events::One(event) => vec![event],
        Events::Many(events) => events,
    }))
}

impl Metadata {
    fn validate(&self, scope: &str) -> Result<(), OkfError> {
        let fields =
            serde_yaml_ng::to_value(self).map_err(|_| invalid(scope, "invalid metadata shape"))?;
        validate_extension(scope, &fields, 0)?;
        for (field, value) in [
            ("title", &self.title),
            ("description", &self.description),
            ("resource", &self.resource),
            ("runtime", &self.runtime),
            ("computation", &self.computation),
        ] {
            if let Some(value) = value {
                nonempty(scope, field, value)?;
            }
        }
        for tag in &self.tags {
            nonempty(scope, "tags", tag)?;
        }
        let mut ids = BTreeSet::new();
        for source in &self.sources {
            nonempty(scope, "sources.resource", &source.resource)?;
            if let Some(id) = &source.id {
                nonempty(scope, "sources.id", id)?;
                if !ids.insert(id) {
                    return Err(invalid(scope, "sources.id must be unique"));
                }
            }
            if let Some(at) = &source.last_modified {
                timestamp(scope, "sources.last_modified", at)?;
            }
            if let Some(window) = &source.usage_window {
                window.validate(scope)?;
            }
        }
        if let Some(window) = &self.usage_window {
            window.validate(scope)?;
        }
        if let Some(event) = &self.generated {
            actor(scope, &event.by)?;
            if let Some(at) = &event.at {
                timestamp(scope, "generated.at", at)?;
            }
        }
        for event in self.verified.iter().flatten() {
            actor(scope, &event.by)?;
            timestamp(scope, "verified.at", &event.at)?;
        }
        if let Some(at) = &self.stale_after {
            timestamp(scope, "stale_after", at)?;
        }
        let mut parameters = BTreeSet::new();
        for parameter in self.parameters.iter().flatten() {
            nonempty(scope, "parameters.name", &parameter.name)?;
            nonempty(scope, "parameters.type", &parameter.kind)?;
            if !parameters.insert(&parameter.name) {
                return Err(invalid(scope, "parameter names must be unique"));
            }
        }
        if let Some(executor) = &self.executor {
            nonempty(scope, "executor.resource", &executor.resource)?;
            for field in &executor.receipt {
                nonempty(scope, "executor.receipt", field)?;
            }
        }
        if let Some(attester) = &self.attester {
            nonempty(scope, "attester.resource", &attester.resource)?;
        }
        if self.extensions.contains_key("type")
            || self.extensions.contains_key("okf_version")
            || self.extensions.contains_key("dbmd_content_sha256")
        {
            return Err(invalid(
                scope,
                "type, okf_version and dbmd_content_sha256 are format-owned fields",
            ));
        }
        Ok(())
    }

    fn overlay(&mut self, overlay: &Self) {
        macro_rules! replace_present { ($($field:ident),+) => { $(if overlay.$field.is_some() { self.$field.clone_from(&overlay.$field); })+ }; }
        replace_present!(
            title,
            description,
            resource,
            usage_window,
            generated,
            status,
            stale_after,
            runtime,
            computation,
            executor,
            attester
        );
        for tag in &overlay.tags {
            if !self.tags.contains(tag) {
                self.tags.push(tag.clone());
            }
        }
        for source in &overlay.sources {
            if let Some(existing) = self
                .sources
                .iter_mut()
                .find(|entry| source.id.is_some() && source.id == entry.id)
            {
                *existing = source.clone();
            } else {
                self.sources.push(source.clone());
            }
        }
        if overlay.verified.is_some() {
            self.verified.clone_from(&overlay.verified);
        }
        if overlay.parameters.is_some() {
            self.parameters.clone_from(&overlay.parameters);
        }
        self.extensions.extend(overlay.extensions.clone());
    }
}

fn validate_extension(scope: &str, value: &Value, depth: usize) -> Result<(), OkfError> {
    if depth > 64 {
        return Err(invalid(
            scope,
            "extension metadata nesting exceeds 64 levels",
        ));
    }
    match value {
        Value::Tagged(_) => {
            return Err(invalid(scope, "custom YAML tags are not portable metadata"))
        }
        Value::Number(number) if number.as_f64().is_some_and(|value| !value.is_finite()) => {
            return Err(invalid(scope, "extension numbers must be finite"))
        }
        Value::Mapping(mapping) => {
            for (key, value) in mapping {
                if !matches!(key, Value::String(_)) {
                    return Err(invalid(scope, "extension mapping keys must be strings"));
                }
                validate_extension(scope, value, depth + 1)?;
            }
        }
        Value::Sequence(items) => {
            for item in items {
                validate_extension(scope, item, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

impl UsageWindow {
    fn validate(&self, scope: &str) -> Result<(), OkfError> {
        if timestamp(scope, "usage_window.from", &self.from)?
            > timestamp(scope, "usage_window.to", &self.to)?
        {
            return Err(invalid(
                scope,
                "usage_window.from must not be after usage_window.to",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct Frontmatter {
    #[serde(rename = "type")]
    kind: String,
    #[serde(flatten)]
    metadata: Metadata,
}

struct Document {
    frontmatter: Frontmatter,
    body: String,
}

impl Document {
    fn parse(path: &str, text: &str) -> Result<Self, OkfError> {
        let normalized = text.replace("\r\n", "\n");
        let Some(rest) = normalized.strip_prefix("---\n") else {
            return Err(invalid(path, "concept requires YAML frontmatter"));
        };
        let Some((yaml, body)) = rest
            .split_once("\n---\n")
            .or_else(|| rest.strip_suffix("\n---").map(|yaml| (yaml, "")))
        else {
            return Err(invalid(path, "unterminated YAML frontmatter"));
        };
        let fields: Value =
            serde_yaml_ng::from_str(yaml).map_err(|_| invalid(path, "invalid YAML frontmatter"))?;
        validate_extension(path, &fields, 0)?;
        let fields = serde_json::to_value(fields)
            .map_err(|_| invalid(path, "invalid frontmatter field shapes"))?;
        let frontmatter = serde_json::from_value(fields).map_err(|_| {
            invalid(
                path,
                "invalid concept frontmatter; check required type and optional field shapes",
            )
        })?;
        Ok(Self {
            frontmatter,
            body: body.trim_start_matches('\n').to_owned(),
        })
    }

    fn validate(&self, path: &str) -> Result<(), OkfError> {
        nonempty(path, "type", &self.frontmatter.kind)?;
        self.frontmatter.metadata.validate(path)?;
        if self.frontmatter.kind == "Attested Computation" {
            let metadata = &self.frontmatter.metadata;
            if metadata.runtime.is_none() {
                return Err(invalid(path, "Attested Computation requires runtime"));
            }
            let inline = computation_blocks(path, &self.body)?;
            match (&metadata.computation, inline) {
                (Some(_), 0) | (None, 1) => {}
                _ => {
                    return Err(invalid(
                        path,
                        "provide either computation path or one fenced block under # Computation",
                    ))
                }
            }
        }
        Ok(())
    }

    fn serialize(&self) -> Result<String, OkfError> {
        let value = serde_yaml_ng::to_value(&self.frontmatter)
            .map_err(|_| invalid("frontmatter", "could not serialize metadata"))?;
        let mut yaml = String::new();
        write_yaml(&mut yaml, &value, 0)?;
        Ok(format!(
            "---\n{yaml}---\n\n{}{}",
            self.body,
            if self.body.ends_with('\n') { "" } else { "\n" }
        ))
    }
}

fn computation_blocks(path: &str, body: &str) -> Result<usize, OkfError> {
    let mut in_section = false;
    let mut fence: Option<(char, usize, bool, bool)> = None;
    let mut blocks = 0;
    for line in body.lines() {
        let indentation = line.bytes().take_while(|byte| *byte == b' ').count();
        let structural = indentation <= 3 && !line.starts_with('\t');
        let line = if structural {
            &line[indentation..]
        } else {
            line
        };
        if let Some((marker, width, has_content, computation)) = &mut fence {
            let count = line.chars().take_while(|value| value == marker).count();
            if structural && count >= *width && line[count..].trim().is_empty() {
                if *computation && !*has_content {
                    return Err(invalid(path, "computation fence must not be empty"));
                }
                blocks += usize::from(*computation);
                fence = None;
            } else if !line.trim().is_empty() {
                *has_content = true;
            }
            continue;
        }
        if !structural {
            continue;
        }
        if line.starts_with("# ") {
            in_section = line == "# Computation";
        } else {
            if let Some(marker @ ('`' | '~')) = line.chars().next() {
                let width = line.chars().take_while(|value| *value == marker).count();
                if width >= 3 && (marker != '`' || !line[width..].contains('`')) {
                    fence = Some((marker, width, false, in_section));
                }
            }
        }
    }
    if fence.is_some_and(|(_, _, _, computation)| computation) {
        return Err(invalid(path, "computation fence is not closed"));
    }
    Ok(blocks)
}

// Quote every string, including extension values. YAML 1.1 consumers otherwise
// interpret names such as `yes`, `off`, and timestamps differently from YAML 1.2.
fn write_yaml(output: &mut String, value: &Value, depth: usize) -> Result<(), OkfError> {
    if depth > 64 {
        return Err(invalid("frontmatter", "metadata nesting exceeds 64 levels"));
    }
    let indent = "  ".repeat(depth);
    match value {
        Value::Mapping(mapping) if !mapping.is_empty() => {
            for (key, value) in mapping {
                let key = match key {
                    Value::String(key)
                        if key
                            .bytes()
                            .all(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                            && !key.is_empty()
                            && !matches!(
                                key.to_ascii_lowercase().as_str(),
                                "y" | "yes" | "n" | "no" | "on" | "off" | "null" | "true" | "false"
                            ) =>
                    {
                        key.clone()
                    }
                    _ => yaml_scalar(key)?,
                };
                let _ = write!(output, "{indent}{key}:");
                write_yaml_value(output, value, depth)?;
            }
        }
        Value::Sequence(items) if !items.is_empty() => {
            for item in items {
                let _ = write!(output, "{indent}-");
                write_yaml_value(output, item, depth)?;
            }
        }
        _ => {
            let _ = writeln!(output, "{indent}{}", yaml_scalar(value)?);
        }
    }
    Ok(())
}

fn write_yaml_value(output: &mut String, value: &Value, depth: usize) -> Result<(), OkfError> {
    if matches!(value, Value::Mapping(items) if !items.is_empty())
        || matches!(value, Value::Sequence(items) if !items.is_empty())
    {
        output.push('\n');
        write_yaml(output, value, depth + 1)
    } else {
        let _ = writeln!(output, " {}", yaml_scalar(value)?);
        Ok(())
    }
}

fn yaml_scalar(value: &Value) -> Result<String, OkfError> {
    if matches!(value, Value::Tagged(_)) {
        return Err(invalid(
            "frontmatter",
            "custom YAML tags are not portable metadata",
        ));
    }
    serde_json::to_string(value)
        .map(|scalar| {
            scalar
                .replace('\u{0085}', "\\u0085")
                .replace('\u{2028}', "\\u2028")
                .replace('\u{2029}', "\\u2029")
        })
        .map_err(|_| {
            invalid(
                "frontmatter",
                "metadata must use portable YAML scalars, sequences and mappings",
            )
        })
}

impl Renderer {
    /// Assembles an OKF bundle from observed catalog concepts and committed knowledge.
    ///
    /// Reached only through [`Renderer::render_with_format`], whose OKF format
    /// carries the knowledge.
    ///
    /// # Errors
    /// Returns errors for invalid metadata, conflicting paths, stale review bindings,
    /// unsafe paths, or failed templates. No external code is executed.
    pub(crate) fn render_okf(
        &self,
        context: &RenderContext,
        version: OkfVersion,
        knowledge: &OkfKnowledge,
    ) -> Result<RenderedArtifact, RenderError> {
        if context.sources().iter().any(|source| !source.nested()) {
            return Err(RenderError::InconsistentSourceLayout);
        }
        let mut files = knowledge.files.clone();
        let mut summaries = BTreeMap::<ArtifactPath, (String, String)>::new();
        for (path, content) in &files {
            if path.as_str().ends_with(".md")
                && !path.as_str().ends_with("/log.md")
                && path.as_str() != "log.md"
            {
                let document = Document::parse(
                    path.as_str(),
                    content
                        .as_text()
                        .ok_or_else(|| invalid(path.as_str(), "concept must be text"))?,
                )?;
                summaries.insert(
                    path.clone(),
                    (
                        document
                            .frontmatter
                            .metadata
                            .title
                            .clone()
                            .unwrap_or_else(|| path.as_str().trim_end_matches(".md").to_owned()),
                        document
                            .frontmatter
                            .metadata
                            .description
                            .clone()
                            .unwrap_or_default(),
                    ),
                );
            }
        }
        let mut known = BTreeMap::new();
        for source in context.sources() {
            for object in source.objects() {
                let path = crate::artifact_object_path(Some(source.id()), object.relative_path())?;
                validate_concept_path(&path)?;
                let title = object
                    .metadata()
                    .map(|metadata| metadata.title.clone())
                    .unwrap_or_else(|| object.relative_path().trim_end_matches(".md").to_owned());
                if known.insert(path.clone(), title).is_some() {
                    return Err(RenderError::DuplicateArtifactPath(path.as_str().to_owned()));
                }
            }
        }
        for id in knowledge.metadata.sources.keys() {
            if !context.sources().iter().any(|source| source.id() == id) {
                return Err(invalid(id, "metadata source is not selected").into());
            }
        }
        for id in knowledge.metadata.concepts.keys() {
            if !known.contains_key(&concept_path(id)?) {
                return Err(invalid(
                    id,
                    "metadata concept does not exist in selected catalog output",
                )
                .into());
            }
        }
        for source in context.sources() {
            for object in source.objects() {
                let path = crate::artifact_object_path(Some(source.id()), object.relative_path())?;
                let mut body = self.env.get_template(object.template())?.render(minijinja::context! { source => source, object => object.data(), heading => "#", detail_heading => "##" })?;
                let mut relations = BTreeSet::new();
                for relationship in object.relationships() {
                    let target =
                        crate::artifact_object_path(Some(source.id()), &relationship.target)?;
                    let text = if let Some(title) = known.get(&target) {
                        format!(
                            "- {}: [{}]({})",
                            label(relationship.relation),
                            label(title),
                            relative_link(&path, &target)
                        )
                    } else {
                        format!(
                            "- {}: {} (outside this bundle's catalog coverage)",
                            label(relationship.relation),
                            crate::inline_code(&relationship.target)
                        )
                    };
                    relations.insert(text);
                }
                if !relations.is_empty() {
                    if !body.ends_with('\n') {
                        body.push('\n');
                    }
                    let _ = write!(
                        body,
                        "\n## Relationships\n\n{}\n",
                        relations.into_iter().collect::<Vec<_>>().join("\n")
                    );
                }
                let mut metadata = Metadata {
                    title: Some(known[&path].clone()),
                    description: object
                        .metadata()
                        .and_then(|metadata| metadata.description.as_deref())
                        .map(one_line)
                        .filter(|description| !description.is_empty()),
                    generated: Some(Generation {
                        by: producer(),
                        at: None,
                        extensions: BTreeMap::new(),
                    }),
                    sources: vec![Provenance {
                        resource: format!(
                            "Catalog metadata from configured dbmd source {} ({})",
                            source.id(),
                            source.backend()
                        ),
                        id: Some("dbmd-catalog".into()),
                        title: Some(format!("{} catalog", source.backend())),
                        author: None,
                        usage_count: None,
                        last_modified: None,
                        usage_window: None,
                        extensions: BTreeMap::new(),
                    }],
                    ..Metadata::default()
                };
                metadata.overlay(&knowledge.metadata.defaults);
                if let Some(overlay) = knowledge.metadata.sources.get(source.id()) {
                    metadata.overlay(overlay);
                }
                let entry = knowledge
                    .metadata
                    .concepts
                    .get(path.as_str().trim_end_matches(".md"));
                if let Some(entry) = entry {
                    metadata.overlay(&entry.metadata);
                }
                metadata.validate(path.as_str())?;
                if metadata
                    .generated
                    .as_ref()
                    .is_some_and(|event| event.by != producer())
                {
                    return Err(invalid(
                        path.as_str(),
                        "generated.by for catalog output must identify the current dbmd producer",
                    )
                    .into());
                }
                let mut semantic = metadata.clone();
                semantic.verified = None;
                if let Some(generated) = &mut semantic.generated {
                    generated.at = None;
                }
                let semantic_document = Document {
                    frontmatter: Frontmatter {
                        kind: object.concept_type().into(),
                        metadata: semantic,
                    },
                    body: body.clone(),
                };
                let digest = format!(
                    "{:x}",
                    Sha256::digest(semantic_document.serialize()?.as_bytes())
                );
                if entry
                    .and_then(|entry| entry.content_sha256.as_deref())
                    .is_some_and(|expected| !expected.eq_ignore_ascii_case(&digest))
                {
                    return Err(invalid(path.as_str(), "content_sha256 no longer matches; review the changed concept and refresh its explicit evidence binding").into());
                }
                metadata
                    .extensions
                    .insert("dbmd_content_sha256".into(), Value::String(digest));
                summaries.insert(
                    path.clone(),
                    (
                        metadata.title.clone().unwrap_or_default(),
                        metadata.description.clone().unwrap_or_default(),
                    ),
                );
                let document = Document {
                    frontmatter: Frontmatter {
                        kind: object.concept_type().into(),
                        metadata,
                    },
                    body,
                };
                nonempty(path.as_str(), "type", &document.frontmatter.kind)?;
                insert(
                    &mut files,
                    path,
                    ArtifactContent::Text(document.serialize()?),
                )?;
            }
        }
        build_indexes(&mut files, &summaries, context, version)?;
        Ok(RenderedArtifact::Directory(files))
    }
}

fn build_indexes(
    files: &mut BTreeMap<ArtifactPath, ArtifactContent>,
    summaries: &BTreeMap<ArtifactPath, (String, String)>,
    context: &RenderContext,
    version: OkfVersion,
) -> Result<(), RenderError> {
    let mut directories = BTreeSet::from([String::new()]);
    for path in files.keys() {
        let mut parts = path.as_str().split('/').collect::<Vec<_>>();
        parts.pop();
        while !parts.is_empty() {
            directories.insert(parts.join("/"));
            parts.pop();
        }
    }
    for source in context.sources() {
        directories.insert(source.id().to_owned());
    }
    for directory in directories.iter().filter(|directory| !directory.is_empty()) {
        if files.contains_key(&directory.parse::<ArtifactPath>()?) {
            return Err(invalid(
                directory,
                "path is both an asset file and a bundle directory",
            )
            .into());
        }
    }
    for directory in &directories {
        let index: ArtifactPath = if directory.is_empty() {
            "index.md".into()
        } else {
            format!("{directory}/index.md")
        }
        .parse()?;
        let mut text = if directory.is_empty() {
            format!(
                "---\nokf_version: \"{}\"\n---\n\n# Database Context\n\n",
                version.as_str()
            )
        } else {
            format!("# {}\n\n", label(directory))
        };
        let mut children = directories
            .iter()
            .filter(|child| !child.is_empty() && parent(child) == directory)
            .cloned()
            .collect::<Vec<_>>();
        if directory.is_empty() {
            children.sort_by_key(|id| {
                (
                    context
                        .sources()
                        .iter()
                        .position(|source| source.id() == id)
                        .unwrap_or(usize::MAX),
                    id.clone(),
                )
            });
        }
        for child in children {
            let title = context
                .sources()
                .iter()
                .find(|source| source.id() == child)
                .map_or_else(
                    || child.rsplit('/').next().unwrap_or(&child).to_owned(),
                    |source| format!("{} ({})", source.id(), source.backend()),
                );
            let target: ArtifactPath = format!("{child}/index.md").parse()?;
            let _ = writeln!(
                text,
                "- [{}]({})",
                label(&title),
                relative_link(&index, &target)
            );
        }
        for (path, content) in files
            .iter()
            .filter(|(path, _)| parent(path.as_str()) == directory)
        {
            let (title, description) = summaries.get(path).cloned().unwrap_or_else(|| {
                (
                    path.as_str()
                        .rsplit('/')
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    String::new(),
                )
            });
            let suffix = if description.is_empty() {
                String::new()
            } else {
                format!(" - {}", label(&one_line(&description)))
            };
            let _ = writeln!(
                text,
                "- [{}]({}){suffix}",
                label(&title),
                relative_link(&index, path)
            );
            let _ = content;
        }
        insert(files, index, ArtifactContent::Text(text))?;
    }
    Ok(())
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

fn relative_link(from: &ArtifactPath, to: &ArtifactPath) -> String {
    let source = parent(from.as_str())
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let target = to.as_str().split('/').collect::<Vec<_>>();
    let common = source
        .iter()
        .zip(&target)
        .take_while(|(left, right)| left == right)
        .count();
    let mut parts = vec![".."; source.len() - common];
    parts.extend_from_slice(&target[common..]);
    // Filenames already encode catalog identifiers; URL-encode '%' again so a
    // browser reaches that literal filename instead of decoding an identifier.
    parts
        .join("/")
        .bytes()
        .fold(String::new(), |mut result, byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'-' | b'_') {
                result.push(char::from(byte));
            } else {
                let _ = write!(result, "%{byte:02X}");
            }
            result
        })
}

fn label(value: &str) -> String {
    let mut value = one_line(value)
        .replace('\\', "\\\\")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    for marker in ['[', ']', '*', '_', '`', '~'] {
        value = value.replace(marker, &format!("\\{marker}"));
    }
    value
}
fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn producer() -> String {
    format!("dbmd/{}", env!("CARGO_PKG_VERSION"))
}
fn concept_path(id: &str) -> Result<ArtifactPath, OkfError> {
    if id.ends_with(".md") {
        return Err(invalid(id, "concept IDs omit the .md suffix"));
    }
    let path: ArtifactPath = format!("{id}.md")
        .parse()
        .map_err(|_| invalid(id, "unsafe concept ID"))?;
    if matches!(
        path.as_str().rsplit('/').next(),
        Some("index.md" | "log.md")
    ) {
        return Err(invalid(id, "reserved concept ID"));
    }
    Ok(path)
}
fn validate_concept_path(path: &ArtifactPath) -> Result<(), RenderError> {
    if !path.as_str().ends_with(".md") {
        return Err(RenderError::InvalidOkfConceptPath(path.as_str().into()));
    }
    if matches!(
        path.as_str().rsplit('/').next(),
        Some("index.md" | "log.md")
    ) {
        return Err(RenderError::ReservedOkfPath(path.as_str().into()));
    }
    Ok(())
}
fn insert(
    files: &mut BTreeMap<ArtifactPath, ArtifactContent>,
    path: ArtifactPath,
    content: ArtifactContent,
) -> Result<(), RenderError> {
    if files.contains_key(&path) {
        return Err(RenderError::DuplicateArtifactPath(path.as_str().into()));
    }
    files.insert(path, content);
    Ok(())
}
fn nonempty(scope: &str, field: &str, value: &str) -> Result<(), OkfError> {
    if value.trim().is_empty() {
        Err(invalid(scope, format!("{field} must not be empty")))
    } else {
        Ok(())
    }
}
fn actor(scope: &str, value: &str) -> Result<(), OkfError> {
    let valid = value
        .strip_prefix("human:")
        .or_else(|| value.strip_prefix("process:"))
        .is_some_and(|id| !id.trim().is_empty())
        || value.split_once('/').is_some_and(|(producer, version)| {
            !producer.trim().is_empty() && !version.trim().is_empty()
        });
    if valid {
        Ok(())
    } else {
        Err(invalid(
            scope,
            "actor must be producer/version, human:id, or process:id",
        ))
    }
}
fn timestamp(scope: &str, field: &str, value: &str) -> Result<OffsetDateTime, OkfError> {
    OffsetDateTime::parse(value, &Rfc3339).map_err(|_| {
        invalid(
            scope,
            format!("{field} requires an ISO 8601 datetime with explicit UTC offset"),
        )
    })
}
fn reject_unbound_events(metadata: &Metadata, scope: &str) -> Result<(), OkfError> {
    if metadata
        .verified
        .as_ref()
        .is_some_and(|events| !events.is_empty())
        || metadata
            .generated
            .as_ref()
            .is_some_and(|event| event.at.is_some())
    {
        Err(invalid(
            scope,
            "review events and generated.at must be bound to an individual concept",
        ))
    } else {
        Ok(())
    }
}
fn validate_log(path: &str, text: &str) -> Result<(), OkfError> {
    if text.starts_with("---") {
        return Err(invalid(path, "log.md does not have frontmatter"));
    }
    let format = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]")
        .expect("static date format is valid");
    let mut previous = None;
    for date in text.lines().filter_map(|line| line.strip_prefix("## ")) {
        let date = time::Date::parse(date, &format)
            .map_err(|_| invalid(path, "log date headings must use YYYY-MM-DD"))?;
        if previous.is_some_and(|previous| previous <= date) {
            return Err(invalid(
                path,
                "log date groups must be unique and newest first",
            ));
        }
        previous = Some(date);
    }
    if previous.is_none() {
        return Err(invalid(path, "log.md requires a dated update group"));
    }
    Ok(())
}

/// A knowledge input does not meet its declared OKF producer contract.
#[derive(Debug, Error)]
#[error("invalid OKF knowledge at `{scope}`: {message}")]
pub struct OkfError {
    scope: String,
    message: String,
}

fn invalid(scope: &str, message: impl Into<String>) -> OkfError {
    OkfError {
        scope: scope.into(),
        message: message.into(),
    }
}
