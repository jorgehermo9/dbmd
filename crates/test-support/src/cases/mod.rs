//! Declarative, format-agnostic project cases shared by application
//! integrations, CLI end-to-end tests, and executable examples.
//!
//! A [`Case`] is a committed project tree plus everything a test needs to run
//! it: sources to create, environment, the [`Interface`] that drives it, the
//! expected outcome, and one or more [`Run`]s. A run either renders a committed
//! configuration unchanged or replaces its `[artifact]` table with one declared
//! in `case.toml`, so one case can exercise several artifact formats. The
//! harness never interprets a format: it asks the interface where an artifact
//! was written and treats every artifact as a tree of path-to-bytes.
//!
//! [`run_case`] owns the shared lifecycle:
//!
//! 1. Materialize the case in a temporary project. Committed folders are never
//!    written in check mode.
//! 2. Render each run through the declared interface.
//! 3. Success: compare the artifact golden, require fresh verification, a
//!    byte-identical second render, no leaked environment or temporary paths,
//!    and read-only drift detection after one output file is edited.
//! 4. Failure: compare the normalized diagnostic golden and require that the
//!    project tree is unchanged.
//! 5. Compare everything observed against the goldens and report a structured
//!    diff, or rewrite the goldens in [`UpdateMode::Update`].

mod golden;
mod model;
mod project;
mod runner;
#[cfg(test)]
mod tests;
mod tree;

pub use golden::{error_chain, Normalizer, UpdateMode};
pub use model::{
    Backend, Case, CaseSource, Expectation, Goldens, InterfaceKind, Run, CASE_MANIFEST,
};
pub use project::CaseProject;
pub use runner::{
    assert_case_tree, run_case, ChangeKind, Freshness, Interface, Invocation, Transcript,
};
pub use tree::{ArtifactTree, TreeDiff};
