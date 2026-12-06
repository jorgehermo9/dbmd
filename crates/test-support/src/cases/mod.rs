//! Declarative, format-agnostic project cases shared by the case suite and
//! executable examples.
//!
//! A [`Case`] is a committed folder: `case.toml`, real project inputs, and the
//! insta snapshots its runs record. `case.toml` declares the interface, the
//! expected outcome, sources, environment, render runs, and command lines. A
//! render run renders the configuration unchanged or with its `[artifact]`
//! table replaced, so one case can exercise several formats. The harness never
//! interprets a format: it asks the interface where the artifact was written
//! and snapshots the path-to-bytes tree with
//! [`ArtifactTree::to_snapshot`](crate::tree::ArtifactTree::to_snapshot).
//!
//! Goldens, comparison, review, and update all belong to insta: snapshots are
//! stored beside `case.toml`, temporary paths and environment values are
//! redacted by insta filters, and `INSTA_UPDATE` or `cargo insta review`
//! accept changes. The harness adds only what insta cannot know: dbmd's own
//! freshness, determinism, leak, and drift checks in [`check_artifact`].

mod model;
mod project;
mod redact;
mod runner;

pub use model::{
    Backend, Case, CaseSource, Command, Expectation, InterfaceKind, Run, CASE_MANIFEST,
};
pub use project::CaseProject;
pub use redact::Redactions;
pub use runner::{
    assert_case_tree, check_artifact, run_case, ChangeKind, Environment, Freshness, Interface,
};
