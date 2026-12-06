use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{ensure, Context, Result};
use dbmd_test_support::cases::{
    check_artifact, Case, CaseProject, CaseSource, Expectation, InterfaceKind, Redactions, Run,
};

use super::{
    library::Library,
    manifest::{Backend, Example, Suite},
};

/// Credentials the server examples use; none may reach an artifact.
const CREDENTIAL_SENTINELS: &[&str] = &[
    "dbmd-password-sentinel",
    "dbmd-engine-secret-sentinel",
    "dbmd-dictionary-secret-sentinel",
    "dbmd-collection-secret-sentinel",
    "dbmd-mariadb-server-secret-sentinel",
];

const SUITE: &str = include_str!("../suite.toml");

pub fn load_suite() -> Suite {
    Suite::parse(SUITE).expect("committed example suite manifest should be valid")
}

pub fn assert_inventory_conforms(suite: &Suite) -> Result<()> {
    assert_inventory_conforms_at(&examples_root(), suite)
}

pub fn assert_inventory_conforms_at(examples_root: &Path, suite: &Suite) -> Result<()> {
    let discovered = discover_example_roots(examples_root)?;
    let registered = suite
        .example
        .iter()
        .map(|example| PathBuf::from(&example.path))
        .collect::<BTreeSet<_>>();

    ensure!(
        discovered == registered,
        "example inventory differs:\n  unregistered: {:?}\n  missing: {:?}",
        discovered.difference(&registered).collect::<Vec<_>>(),
        registered.difference(&discovered).collect::<Vec<_>>()
    );

    for example in &suite.example {
        assert_example_structure(examples_root, example)?;
    }
    Ok(())
}

pub fn schema_sql(example: &Example, source_id: &str) -> Result<String> {
    let source = example
        .source
        .iter()
        .find(|source| source.id == source_id)
        .with_context(|| format!("example `{}` has no source `{source_id}`", example.path))?;
    read_sql_directory(&examples_root().join(&example.path).join(&source.schema_dir))
}

/// Checks every configuration of `example` against its committed artifact
/// with dbmd itself: `verify` must report the committed output fresh, and the
/// shared artifact checks must hold. Regenerate with `just examples-update`,
/// which runs each example's own `just render`.
pub fn run_example(example: &Example, environment: BTreeMap<String, String>) -> Result<()> {
    let root = examples_root().join(&example.path);
    let case = Case {
        name: format!("examples/{}", example.path),
        summary: "Executable example".into(),
        interface: InterfaceKind::Library,
        expect: Some(Expectation::Artifact),
        sources: example
            .source
            .iter()
            .map(|source| CaseSource {
                id: source.id.clone(),
                backend: source.backend,
                schema_dir: PathBuf::from(&source.schema_dir),
                path: None,
            })
            .collect(),
        environment,
        runs: config_names(&root)?
            .into_iter()
            .map(|config| Run {
                name: config
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().replace('.', "-"))
                    .unwrap_or_default(),
                config,
                artifact: None,
            })
            .collect(),
        commands: Vec::new(),
        forbidden: CREDENTIAL_SENTINELS
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        root,
    };
    case.validate()?;
    let project = CaseProject::materialize(&case)?;
    let redactions = Redactions::new(project.root(), &case.environment);
    for run in &case.runs {
        check_artifact(
            &Library,
            project.config(run),
            &case.environment,
            &redactions,
            &case.forbidden,
        )
        .with_context(|| {
            format!(
                "example `{}` config `{}`; if the change is intended, run `just examples-update` and review the git diff",
                example.path,
                run.config.display()
            )
        })?;
    }
    Ok(())
}

fn assert_example_structure(examples_root: &Path, example: &Example) -> Result<()> {
    let root = examples_root.join(&example.path);
    for required in ["README.md", "justfile"] {
        ensure!(
            root.join(required).is_file(),
            "example `{}` is missing `{required}`",
            example.path
        );
    }

    let recipes = just_recipes(&root.join("justfile"))?;
    for recipe in ["render", "verify", "down"] {
        ensure!(
            recipes.contains(recipe),
            "example `{}` justfile is missing `{recipe}`",
            example.path
        );
    }

    let configs = config_names(&root)?;
    ensure!(
        !configs.is_empty(),
        "example `{}` has no dbmd config",
        example.path
    );
    for config in &configs {
        assert_config_sources(&root.join(config), example)?;
        let output = configured_destination(&root.join(config))?;
        ensure!(
            root.join(&output).exists(),
            "example `{}` config `{}` is missing artifact `{}`; create it with `just examples-update`",
            example.path,
            config.display(),
            output.display()
        );
    }

    for source in &example.source {
        let schema_dir = root.join(&source.schema_dir);
        ensure!(
            schema_dir.is_dir(),
            "example `{}` source `{}` is missing schema directory `{}`",
            example.path,
            source.id,
            source.schema_dir
        );
        ensure!(
            !sql_files(&schema_dir)?.is_empty(),
            "example `{}` source `{}` has no SQL files",
            example.path,
            source.id
        );
    }

    let embedded_sources = example
        .source
        .iter()
        .filter(|source| source.backend.is_embedded())
        .collect::<Vec<_>>();
    if !embedded_sources.is_empty() {
        let justfile = fs::read_to_string(root.join("justfile"))?;
        for source in embedded_sources {
            let initializer = match source.backend {
                Backend::Sqlite => "sqlite3",
                Backend::Duckdb => "duckdb",
                _ => unreachable!("only embedded sources were selected"),
            };
            ensure!(
                justfile.contains(initializer) && justfile.contains(&source.schema_dir),
                "example `{}` does not initialize source `{}` from its schema in the justfile",
                example.path,
                source.id
            );
        }
    }

    let server_sources = example
        .source
        .iter()
        .filter(|source| !source.backend.is_embedded())
        .collect::<Vec<_>>();
    if !server_sources.is_empty() {
        assert_compose_contract(&root, &server_sources)?;
    }
    Ok(())
}

fn assert_compose_contract(root: &Path, sources: &[&super::manifest::ExampleSource]) -> Result<()> {
    let compose_path = root.join("compose.yaml");
    ensure!(
        compose_path.is_file(),
        "server example `{}` is missing compose.yaml",
        root.display()
    );
    let compose = fs::read_to_string(&compose_path)?;
    ensure!(
        compose.contains("healthcheck:"),
        "compose file `{}` has no health check",
        compose_path.display()
    );

    for source in sources {
        let image = match source.backend {
            Backend::Postgres => "postgres:18.4-alpine",
            Backend::Clickhouse => "clickhouse/clickhouse-server:26.6.1.1193",
            Backend::Mysql => "mysql:9.7.1",
            Backend::Mariadb => "mariadb:12.3.2",
            Backend::Duckdb | Backend::Sqlite => unreachable!("embedded sources were filtered out"),
        };
        ensure!(
            compose.contains(&format!("image: {image}")),
            "compose file `{}` does not pin `{image}`",
            compose_path.display()
        );
        ensure!(
            compose.contains(&format!(
                "./{}:/docker-entrypoint-initdb.d:ro",
                source.schema_dir
            )),
            "compose file `{}` does not mount source `{}` schema read-only",
            compose_path.display(),
            source.id
        );
        if source.backend == Backend::Clickhouse {
            ensure!(
                compose.contains("system.workloads") && compose.contains("analytics_interactive"),
                "compose file `{}` health check does not wait for ClickHouse initialization",
                compose_path.display()
            );
        }
    }
    Ok(())
}

fn assert_config_sources(config_path: &Path, example: &Example) -> Result<()> {
    let config = parse_toml(config_path)?;
    let sources = config
        .get("sources")
        .and_then(toml::Value::as_table)
        .context("config has no [sources] table")?;
    let expected = example
        .source
        .iter()
        .map(|source| source.id.as_str())
        .collect::<BTreeSet<_>>();
    let actual = sources.keys().map(String::as_str).collect::<BTreeSet<_>>();
    ensure!(
        actual == expected,
        "config `{}` sources differ from manifest: expected {expected:?}, found {actual:?}",
        config_path.display()
    );

    for source in &example.source {
        let backend = sources
            .get(&source.id)
            .and_then(toml::Value::as_table)
            .and_then(|value| value.get("backend"))
            .and_then(toml::Value::as_str)
            .with_context(|| format!("source `{}` has no backend", source.id))?;
        ensure!(
            backend == source.backend.as_str(),
            "config `{}` source `{}` backend `{backend}` differs from manifest `{}`",
            config_path.display(),
            source.id,
            source.backend.as_str()
        );
    }
    Ok(())
}

fn discover_example_roots(root: &Path) -> Result<BTreeSet<PathBuf>> {
    fn visit(root: &Path, current: &Path, found: &mut BTreeSet<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                visit(root, &path, found)?;
            } else if is_dbmd_config(&path) {
                let parent = path.parent().context("config should have a parent")?;
                found.insert(parent.strip_prefix(root)?.to_path_buf());
            }
        }
        Ok(())
    }

    let mut found = BTreeSet::new();
    visit(root, root, &mut found)?;
    Ok(found)
}

fn config_names(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(root)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| is_dbmd_config(path))
        .map(|path| {
            path.file_name()
                .map(PathBuf::from)
                .context("config should have a filename")
        })
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn is_dbmd_config(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("toml"))
        && path
            .file_stem()
            .and_then(OsStr::to_str)
            .is_some_and(|stem| stem == "dbmd" || stem.starts_with("dbmd."))
}

fn configured_destination(config_path: &Path) -> Result<PathBuf> {
    let config = parse_toml(config_path)?;
    let destination = config
        .get("artifact")
        .and_then(toml::Value::as_table)
        .and_then(|artifact| artifact.get("destination"))
        .and_then(toml::Value::as_table)
        .context("config has no artifact destination")?;
    let paths = ["file", "directory"]
        .into_iter()
        .filter_map(|key| destination.get(key).and_then(toml::Value::as_str))
        .collect::<Vec<_>>();
    ensure!(
        paths.len() == 1,
        "artifact destination must declare exactly one of `file` or `directory`"
    );
    let output = PathBuf::from(paths[0]);
    ensure!(
        !output.is_absolute()
            && !output
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir)),
        "example output must stay inside its project: {}",
        output.display()
    );
    Ok(output)
}

fn parse_toml(path: &Path) -> Result<toml::Value> {
    toml::from_str(&fs::read_to_string(path)?)
        .with_context(|| format!("failed to parse `{}`", path.display()))
}

fn read_sql_directory(path: &Path) -> Result<String> {
    let mut sql = String::new();
    for file in sql_files(path)? {
        sql.push_str(&fs::read_to_string(&file)?);
        sql.push('\n');
    }
    Ok(sql)
}

fn sql_files(path: &Path) -> Result<Vec<PathBuf>> {
    let mut files = fs::read_dir(path)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension() == Some(OsStr::new("sql")))
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

fn just_recipes(path: &Path) -> Result<BTreeSet<String>> {
    let contents = fs::read_to_string(path)?;
    Ok(contents
        .lines()
        .filter(|line| !line.starts_with(char::is_whitespace))
        .filter_map(|line| line.split_once(':').map(|(recipe, _)| recipe))
        .filter(|line| !line.starts_with('[') && !line.contains(" := "))
        .filter_map(|recipe| recipe.split_whitespace().next())
        .map(str::to_owned)
        .collect())
}

fn examples_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}
