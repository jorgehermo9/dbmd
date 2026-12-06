//! The application library as a declarative-case [`Interface`].

use std::path::{Path, PathBuf};

use dbmd_app::{
    explain, render, verify, ArtifactChangeKind, ExplainDestination, ExplainRequest, RenderRequest,
    VerifyRequest,
};
use dbmd_test_support::cases::{ChangeKind, Environment, Freshness, Interface, InterfaceKind};

/// Drives `dbmd_app::render`, `verify`, and `explain`.
pub struct Library;

impl Interface for Library {
    fn kind(&self) -> InterfaceKind {
        InterfaceKind::Library
    }

    fn render(
        &self,
        config: &Path,
        environment: &Environment,
        _snapshot: Option<&str>,
    ) -> Result<(), String> {
        render(RenderRequest::with_environment(config, environment.clone()))
            .map(drop)
            .map_err(|error| format!("{error:#}"))
    }

    fn verify(&self, config: &Path, environment: &Environment) -> Result<Freshness, String> {
        let report =
            verify(VerifyRequest::with_environment(config, environment.clone()).with_diff(true))
                .map_err(|error| format!("{error:#}"))?;
        if report.is_fresh() {
            return Ok(Freshness::Fresh);
        }
        Ok(Freshness::Drifted {
            changes: report
                .changes
                .into_iter()
                .map(|change| {
                    let kind = match change.kind {
                        ArtifactChangeKind::Added => ChangeKind::Added,
                        ArtifactChangeKind::Modified => ChangeKind::Modified,
                        ArtifactChangeKind::Deleted => ChangeKind::Deleted,
                    };
                    (change.path, kind)
                })
                .collect(),
            diff: report.diff,
        })
    }

    fn destination(&self, config: &Path, environment: &Environment) -> Result<PathBuf, String> {
        let report = explain(ExplainRequest::with_environment(
            config,
            environment.clone(),
        ))
        .map_err(|error| format!("{error:#}"))?;
        match report.destination {
            ExplainDestination::Filesystem { display_path, .. } if display_path.is_absolute() => {
                Ok(display_path)
            }
            ExplainDestination::Filesystem { display_path, .. } => Ok(config
                .parent()
                .expect("configuration has a directory")
                .join(display_path)),
            ExplainDestination::Stdout => Err("the artifact destination is standard output".into()),
        }
    }
}
