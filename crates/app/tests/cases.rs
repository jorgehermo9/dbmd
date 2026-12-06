//! Declarative application cases under `tests/cases/`, one test per folder.
//!
//! Each folder holds a `case.toml`, its inputs, and `expected/` goldens; the
//! shared lifecycle lives in `dbmd_test_support::cases`. Add a case with
//! `just case-new <name>` and accept goldens with `just cases-update`.

#[path = "support/library.rs"]
mod library;

use std::path::{Path, PathBuf};

use dbmd_test_support::cases::{assert_case_tree, run_case, Case, UpdateMode};
use library::Library;
use rstest::rstest;

const ACCEPT: &str = "just cases-update";

fn cases_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases")
}

#[rstest]
fn case(#[files("tests/cases/**/case.toml")] manifest: PathBuf) {
    let case =
        Case::load(&manifest, &cases_root(), ACCEPT).unwrap_or_else(|error| panic!("{error:#}"));
    run_case(&case, &Library, UpdateMode::from_env("DBMD_CASES_UPDATE"))
        .unwrap_or_else(|error| panic!("{error:#}"));
}

#[test]
fn every_file_belongs_to_exactly_one_case() {
    assert_case_tree(&cases_root()).unwrap_or_else(|error| panic!("{error:#}"));
}
