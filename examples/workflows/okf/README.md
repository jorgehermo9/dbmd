# Open Knowledge Format bundle

This project combines a real SQLite catalog with business definitions, policy,
provenance, and a parameterized computation in an Open Knowledge Format (OKF)
v0.2 bundle. The fictional application manages organizations and accounts.

Requirements: `dbmd`, `just`, and the `sqlite3` command-line client.

```sh
just render
just verify
```

The recipes recreate `runtime/app.db` from the committed schema, so there is no
manual database setup. Inspect `dbmd.toml` for the format and destination
contract and `database.okf/` for the generated bundle. Run `just down` to remove
the disposable database.

## What to inspect

- `knowledge.toml` adds titles, descriptions, tags, ownership, and policy
  provenance to exact generated catalog concepts.
- `knowledge/metrics/active-accounts.md` defines a business metric with
  citations and links to the observed tables and views.
- `knowledge/computations/active-accounts.md` declares runtime, parameters, the
  SQL asset, and an executor receipt contract. It deliberately claims no review
  or attestation; those belong to a consuming system.
- `knowledge/references/` holds the policy, operational instructions, and SQL.
- `knowledge/log.md` is a committed author-supplied update log, not a generated
  clock-dependent history.
- `database.okf/` combines those inputs with generated semantic types, raw
  database titles, catalog provenance, foreign-key links, and progressive indexes.

`metadata` and `content` are paths relative to this project's `dbmd.toml`.
`database.okf` is an explicit output choice, not a reserved OKF discovery name.
Edit inputs in `knowledge/`, never their copies in `database.okf/`. Rendering
replaces the complete generated bundle; verification detects changed inputs or
output without writing anything.

`dbmd render` does not execute the packaged computation or fetch referenced
resources. Generation is not verification. If you review a generated concept,
its `dbmd_content_sha256` can bind an explicit review event in `knowledge.toml`;
see the [trust contract](../../../docs/product/features/okf.md#trust-and-evidence)
before adding such evidence. No illustrative metadata here claims a real human
approval or empirical usage history.
