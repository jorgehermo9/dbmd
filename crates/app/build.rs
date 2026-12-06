//! Recompiles the `cases` integration test when case folders change.
//!
//! `rstest`'s `#[files]` expands its glob at compile time; without this hint a
//! newly added case folder would not run until an unrelated source change.

fn main() {
    println!("cargo::rerun-if-changed=tests/cases");
}
