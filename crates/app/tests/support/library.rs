//! The application library as a declarative-case [`Interface`].

use std::{collections::BTreeMap, path::Path};

use dbmd_app::{render, verify, ArtifactChangeKind, RenderRequest, VerifyRequest};
use dbmd_test_support::cases::{
    error_chain, ChangeKind, Freshness, Interface, InterfaceKind, Invocation,
};

/// Drives cases through `dbmd_app::render` and `dbmd_app::verify`.
pub struct Library;

impl Interface for Library {
    fn kind(&self) -> InterfaceKind {
        InterfaceKind::Library
    }

    fn render(&self, config: &Path, environment: &BTreeMap<String, String>) -> Invocation {
        let result = render(RenderRequest::with_environment(config, environment.clone()))
            .map_err(|error| error_chain(&error))
            .and_then(|report| {
                report
                    .output
                    .path()
                    .map(Path::to_path_buf)
                    .ok_or_else(|| "render wrote to standard output".to_owned())
            });
        Invocation {
            result,
            transcript: None,
        }
    }

    fn verify(
        &self,
        config: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Result<Freshness, String> {
        let report =
            verify(VerifyRequest::with_environment(config, environment.clone()).with_diff(true))
                .map_err(|error| error_chain(&error))?;
        if report.is_fresh() {
            return Ok(Freshness::Fresh);
        }
        if report.diff.is_none() {
            return Err("verify reported drift without the requested diff".into());
        }
        Ok(Freshness::Drifted(
            report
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
        ))
    }
}
