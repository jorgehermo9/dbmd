# Open Knowledge Format bundle

This project renders one SQLite catalog as an Open Knowledge Format (OKF) v0.2
bundle. dbmd owns the bundle organization, adds the required semantic concept
types, and preserves the full database detail in Markdown.

Requirements: `dbmd`, `just`, and the `sqlite3` command-line client.

```sh
just render
just verify
```

The recipes recreate `runtime/app.db` from the committed schema, so there is no
manual database setup. Inspect `dbmd.toml` for the format and destination
contract and `database.okf/` for the generated bundle. Run `just down` to remove
the disposable database.
