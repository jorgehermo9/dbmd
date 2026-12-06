set shell := ["bash", "-euo", "pipefail", "-c"]

# List the supported development workflows.
default:
    @just --list

# Format Rust and Just sources.
fmt:
    cargo fmt --all
    just --fmt --unstable

# Check Rust and Just formatting without changing files.
fmt-check:
    cargo fmt --all -- --check
    just --fmt --unstable --check

# Validate the GitHub Actions workflow and its shell steps.
workflow-lint:
    @command -v actionlint >/dev/null || { printf 'actionlint is required: https://github.com/rhysd/actionlint\n' >&2; exit 127; }
    actionlint

# Run every test layer, or one backend's adapter and application slice.
test backend="all" snapshots="check": (_run-test-suite backend snapshots)

# Run workspace unit tests only.
test-unit snapshots="check": (_run-unit snapshots)

# Run every integration subtype, or one backend's compatibility and application slice.
test-integration backend="all" snapshots="check": (_run-integration-suite backend snapshots)

# Run hermetic crate integration tests only.
test-integration-hermetic snapshots="check": (_run-integration-hermetic snapshots)

# Run real-database compatibility integrations for every backend, or one selected backend.
test-integration-backend backend="all" snapshots="check": (_run-integration-backend backend snapshots)

# Run application integrations for every target, local targets, or one backend.
test-integration-application target="all" snapshots="check": (_run-integration-application target snapshots)

# Run compiled CLI end-to-end tests only.
test-e2e snapshots="check": (_run-e2e snapshots)

# Run CLI-to-upstream OKF consumer end-to-end tests (requires Docker).
test-e2e-okf:
    @command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }
    INSTA_UPDATE=no cargo nextest run -p dbmd --features okf-interop-tests --test okf_interop --profile "${NEXTEST_PROFILE:-default}" -E 'kind(test) & binary(=okf_interop)'

# Run executable example application integrations for all targets or one selected target.
test-examples target="all": (_run-examples target)

# Regenerate committed example artifacts with dbmd itself: each example's own `just render`.
[positional-arguments]
examples-update target="all":
    #!/usr/bin/env bash
    set -euo pipefail
    target="$1"
    cargo build -p dbmd --quiet
    export PATH="$PWD/target/debug:$PATH"
    selected=()
    while IFS= read -r example; do
        case "$target" in
            all) selected+=("$example") ;;
            local) [[ -f "$example/compose.yaml" ]] || selected+=("$example") ;;
            *) if [[ "$example" == "examples/$target" || "$example" == "$target" || "$example" == */"$target" ]]; then selected+=("$example"); fi ;;
        esac
    done < <(find examples -name justfile -exec dirname {} \; | sort)
    if [[ ${#selected[@]} -eq 0 ]]; then
        printf 'no example matches `%s`; expected all, local, or an example path such as workflows/okf\n' "$target" >&2
        exit 2
    fi
    for example in "${selected[@]}"; do
        printf '==> %s\n' "$example"
        just --justfile "$example/justfile" --working-directory "$example" render
        just --justfile "$example/justfile" --working-directory "$example" down
    done
    printf 'Example artifacts were rendered by dbmd; review them as user-facing documentation.\n'

# Update snapshots for every test layer, or one backend slice.
snapshots backend="all": (_run-test-suite backend "update")
    @printf 'Snapshot files were updated directly; review their git diff before committing.\n'

# Run the declarative case suite with insta, rejecting unreferenced snapshots.
test-cases:
    @command -v cargo-insta >/dev/null || { printf 'cargo-insta is required: https://insta.rs/docs/cli/\n' >&2; exit 127; }
    cargo insta test -p dbmd --test cases --test-runner nextest --disable-nextest-doctest --check --unreferenced=reject

# Accept every case snapshot change and delete unreferenced snapshots; review the git diff.
cases-update:
    @command -v cargo-insta >/dev/null || { printf 'cargo-insta is required: https://insta.rs/docs/cli/\n' >&2; exit 127; }
    cargo insta test -p dbmd --test cases --test-runner nextest --disable-nextest-doctest --accept --unreferenced=delete
    @printf 'Case snapshots were accepted directly; review their git diff, or use `cargo insta review` for pending ones.\n'

# Scaffold a declarative case, e.g. `just case-new knowledge/my-case` or `just case-new cli/render/my-flag cli`.
[positional-arguments]
case-new name interface="library":
    #!/usr/bin/env bash
    set -euo pipefail
    name="$1"
    interface="${2:-library}"
    case "$interface" in
        library|cli) ;;
        *) printf 'unknown interface: %s\nexpected one of: library, cli\n' "$interface" >&2; exit 2 ;;
    esac
    if [[ ! "$name" =~ ^[a-z0-9][a-z0-9_-]*(/[a-z0-9][a-z0-9_-]*)*$ ]]; then
        printf 'case name must be lowercase path segments of letters, digits, `-` or `_`: %s\n' "$name" >&2
        exit 2
    fi
    folder="crates/cli/tests/cases/$name"
    if [[ -e "$folder" ]]; then
        printf 'case already exists: %s\n' "$folder" >&2
        exit 1
    fi
    mkdir -p "$folder/schema/app"
    printf '%s\n' \
        'summary = "Describe the observable behavior this case proves"' \
        "interface = \"$interface\"" \
        'expect = "artifact" # or "error"; omit when the case declares only [[command]]s' \
        '' \
        '[[source]]' \
        'id = "app"' \
        'backend = "sqlite"' \
        'schema_dir = "schema/app"' \
        '' \
        '# One [[artifact]] per format; every key except `name` replaces the' \
        '# `[artifact]` table of dbmd.toml for that render run.' \
        '[[artifact]]' \
        'name = "dbmd-file"' \
        'format = { kind = "dbmd" }' \
        'destination = { file = "DATABASE.md" }' \
        '' \
        '# CLI cases may also snapshot command lines and their filesystem effects:' \
        '# [[command]]' \
        '# name = "explain"' \
        '# args = ["explain"]' \
        '# status = 0' \
        > "$folder/case.toml"
    printf '%s\n' '[sources.app]' 'backend = "sqlite"' 'path = "app.db"' > "$folder/dbmd.toml"
    printf '%s\n' 'CREATE TABLE users (' '    id INTEGER PRIMARY KEY' ');' > "$folder/schema/app/001_tables.sql"
    printf 'Created %s\nEdit its inputs, run `just cases-update`, and review the new snapshots.\nAdd the case to crates/cli/tests/cases/COVERAGE.md.\n' "$folder"

# Run strict Clippy for the workspace, or one backend and its application slice.
lint backend="all": (_run-lint backend)

# Run formatting, workflow validation, strict Clippy, and tests.
check backend="all": fmt-check workflow-lint (lint backend) (test backend "check")

[positional-arguments]
[private]
_run-test-suite backend snapshots:
    #!/usr/bin/env bash
    set -euo pipefail

    backend="$1"
    snapshots="$2"

    require_nextest() {
        command -v cargo-nextest >/dev/null || {
            printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2
            exit 127
        }
    }

    snapshot_environment() {
        case "$1" in
            check)
                export INSTA_UPDATE=no
                ;;
            update)
                export INSTA_UPDATE=always
                ;;
            *)
                printf 'unknown snapshot mode: %s\nexpected one of: check, update\n' "$1" >&2
                exit 2
                ;;
        esac
    }

    validate_backend() {
        case "$1" in
            all|sqlite|postgres|clickhouse|mysql|mariadb|duckdb)
                ;;
            *)
                printf 'unknown backend: %s\nexpected one of: all, sqlite, postgres, clickhouse, mysql, mariadb, duckdb\n' "$1" >&2
                exit 2
                ;;
        esac
    }

    require_nextest
    snapshot_environment "$snapshots"
    validate_backend "$backend"

    if [[ "$backend" != all ]]; then
        just _run-integration-suite "$backend" "$snapshots"
        exit 0
    fi

    just _run-unit "$snapshots"
    just _run-integration-suite all "$snapshots"
    just _run-e2e "$snapshots"
    just test-e2e-okf

[positional-arguments]
[private]
_run-unit snapshots:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }
    case "$1" in
        check) export INSTA_UPDATE=no ;;
        update) export INSTA_UPDATE=always ;;
        *) printf 'unknown snapshot mode: %s\nexpected one of: check, update\n' "$1" >&2; exit 2 ;;
    esac
    cargo nextest run --workspace --all-features --lib --bins --profile "${NEXTEST_PROFILE:-default}" -E 'kind(lib) | kind(bin)'

[positional-arguments]
[private]
_run-integration-suite backend snapshots:
    #!/usr/bin/env bash
    set -euo pipefail

    backend="$1"
    snapshots="$2"
    case "$backend" in
        all|sqlite|postgres|clickhouse|mysql|mariadb|duckdb) ;;
        *)
            printf 'unknown backend: %s\nexpected one of: all, sqlite, postgres, clickhouse, mysql, mariadb, duckdb\n' "$backend" >&2
            exit 2
            ;;
    esac

    if [[ "$backend" == all ]]; then
        just _run-integration-hermetic "$snapshots"
        just _run-integration-backend all "$snapshots"
        just _run-integration-application all "$snapshots"
    else
        just _run-integration-backend "$backend" "$snapshots"
        just _run-integration-application "$backend" "$snapshots"
    fi

[positional-arguments]
[private]
_run-integration-hermetic snapshots:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }
    case "$1" in
        check) export INSTA_UPDATE=no ;;
        update) export INSTA_UPDATE=always ;;
        *) printf 'unknown snapshot mode: %s\nexpected one of: check, update\n' "$1" >&2; exit 2 ;;
    esac
    cargo nextest run --workspace \
        --exclude dbmd \
        --exclude dbmd-app \
        --exclude dbmd-backend-sqlite \
        --exclude dbmd-backend-postgres \
        --exclude dbmd-backend-clickhouse \
        --exclude dbmd-backend-mysql \
        --exclude dbmd-backend-mariadb \
        --exclude dbmd-backend-duckdb \
        --profile "${NEXTEST_PROFILE:-default}" \
        -E 'kind(test)'

[positional-arguments]
[private]
_run-integration-backend backend snapshots:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }

    backend="$1"
    snapshots="$2"
    profile="${NEXTEST_PROFILE:-default}"

    case "$snapshots" in
        check) export INSTA_UPDATE=no ;;
        update) export INSTA_UPDATE=always ;;
        *) printf 'unknown snapshot mode: %s\nexpected one of: check, update\n' "$snapshots" >&2; exit 2 ;;
    esac

    run_backend() {
        local selected="$1"
        case "$selected" in
            sqlite|duckdb)
                cargo nextest run -p "dbmd-backend-${selected}" --profile "$profile" -E 'kind(test)'
                ;;
            postgres|clickhouse|mysql|mariadb)
                cargo nextest run -p "dbmd-backend-${selected}" --features "${selected}-tests" --profile "$profile" -E 'kind(test)'
                ;;
            *)
                printf 'unknown backend: %s\nexpected one of: all, sqlite, postgres, clickhouse, mysql, mariadb, duckdb\n' "$selected" >&2
                exit 2
                ;;
        esac
    }

    if [[ "$backend" == all ]]; then
        for selected in sqlite duckdb postgres clickhouse mysql mariadb; do
            run_backend "$selected"
        done
    else
        run_backend "$backend"
    fi

[positional-arguments]
[private]
_run-integration-application target snapshots:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }

    target="$1"
    snapshots="$2"
    profile="${NEXTEST_PROFILE:-default}"

    case "$snapshots" in
        check) export INSTA_UPDATE=no ;;
        update) export INSTA_UPDATE=always ;;
        *) printf 'unknown snapshot mode: %s\nexpected one of: check, update\n' "$snapshots" >&2; exit 2 ;;
    esac

    run_application() {
        local selected="$1"
        case "$selected" in
            local)
                cargo nextest run -p dbmd-app --profile "$profile" -E 'kind(test)'
                ;;
            sqlite)
                cargo nextest run -p dbmd-app --test render --profile "$profile" -E 'kind(test) & binary(=render)'
                just _run-examples sqlite
                ;;
            duckdb)
                cargo nextest run -p dbmd-app --test duckdb --profile "$profile" -E 'kind(test) & binary(=duckdb)'
                just _run-examples duckdb
                ;;
            postgres|clickhouse|mysql|mariadb)
                cargo nextest run -p dbmd-app --features "${selected}-tests" --test "$selected" --test "examples_${selected}" --profile "$profile" -E "kind(test) & (binary(=${selected}) | binary(=examples_${selected}))"
                ;;
            full)
                just _run-examples full
                ;;
            *)
                printf 'unknown application integration target: %s\nexpected one of: all, local, sqlite, postgres, clickhouse, mysql, mariadb, duckdb, full\n' "$selected" >&2
                exit 2
                ;;
        esac
    }

    if [[ "$target" == all ]]; then
        run_application local
        for server_backend in postgres clickhouse mysql mariadb; do
            run_application "$server_backend"
        done
        run_application full
    else
        run_application "$target"
    fi

[positional-arguments]
[private]
_run-e2e snapshots:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }
    command -v cargo-insta >/dev/null || { printf 'cargo-insta is required: https://insta.rs/docs/cli/\n' >&2; exit 127; }
    case "$1" in
        check) cargo insta test -p dbmd --test-runner nextest --nextest-profile "${NEXTEST_PROFILE:-default}" --disable-nextest-doctest --check --unreferenced=reject ;;
        update) cargo insta test -p dbmd --test-runner nextest --nextest-profile "${NEXTEST_PROFILE:-default}" --disable-nextest-doctest --accept --unreferenced=delete ;;
        *) printf 'unknown snapshot mode: %s\nexpected one of: check, update\n' "$1" >&2; exit 2 ;;
    esac

[positional-arguments]
[private]
_run-examples target:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v cargo-nextest >/dev/null || { printf 'cargo-nextest is required: https://nexte.st/docs/installation/\n' >&2; exit 127; }

    target="$1"
    profile="${NEXTEST_PROFILE:-default}"
    run_target() {
        local selected="$1"
        case "$selected" in
            local)
                cargo nextest run -p dbmd-app --test examples --profile "$profile" -E 'kind(test) & binary(=examples)'
                ;;
            sqlite)
                cargo nextest run -p dbmd-app --test examples --profile "$profile" -E 'kind(test) & binary(=examples) & test(/sqlite|layout|custom_template|canonical_lifecycle|embedded_multi_source|example_inventory/)'
                ;;
            duckdb)
                cargo nextest run -p dbmd-app --test examples --profile "$profile" -E 'kind(test) & binary(=examples) & test(/duckdb|embedded_multi_source|example_inventory/)'
                ;;
            postgres|clickhouse|mysql|mariadb)
                cargo nextest run -p dbmd-app --features "${selected}-tests" --test "examples_${selected}" --profile "$profile" -E "kind(test) & binary(=examples_${selected})"
                ;;
            full)
                cargo nextest run -p dbmd-app --features full-examples --test examples_full --profile "$profile" -E 'kind(test) & binary(=examples_full)'
                ;;
            *)
                printf 'unknown example target: %s\nexpected one of: all, local, sqlite, postgres, clickhouse, mysql, mariadb, duckdb, full\n' "$selected" >&2
                exit 2
                ;;
        esac
    }

    if [[ "$target" == all ]]; then
        run_target local
        for selected in postgres clickhouse mysql mariadb full; do
            run_target "$selected"
        done
    else
        run_target "$target"
    fi

[positional-arguments]
[private]
_run-lint backend:
    #!/usr/bin/env bash
    set -euo pipefail

    backend="$1"
    case "$backend" in
        all)
            cargo clippy --workspace --all-targets --all-features -- -D warnings
            ;;
        sqlite|duckdb)
            cargo clippy -p "dbmd-backend-${backend}" --all-targets --all-features -- -D warnings
            app_test=render
            [[ "$backend" == duckdb ]] && app_test=duckdb
            cargo clippy -p dbmd-app --test "$app_test" --test examples -- -D warnings
            ;;
        postgres|clickhouse|mysql|mariadb)
            feature="${backend}-tests"
            cargo clippy -p "dbmd-backend-${backend}" --all-targets --features "$feature" -- -D warnings
            cargo clippy -p dbmd-app --features "$feature" --test "$backend" --test "examples_${backend}" -- -D warnings
            ;;
        *)
            printf 'unknown backend: %s\nexpected one of: all, sqlite, postgres, clickhouse, mysql, mariadb, duckdb\n' "$backend" >&2
            exit 2
            ;;
    esac
