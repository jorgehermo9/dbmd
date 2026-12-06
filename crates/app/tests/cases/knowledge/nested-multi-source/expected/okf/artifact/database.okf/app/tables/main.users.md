---
type: "SQLite Table"
title: "main.users"
tags:
  - "operational"
sources:
  -
    resource: "Catalog metadata from configured dbmd source app (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
"dbmd_content_sha256": "d4fdff30e1b43c351982d3f0be0b2515d3fb43cea2491adf8f0cc7736734fc25"
---

# `main.users`

## Columns

| Column | Type | Nullable | Default | Notes |
|---|---|---|---|---|
| `id` | `INTEGER` | no | - |  |
| `email` | `TEXT` | no | - |  |


## Constraints

| Name | Kind | Columns | Details |
|---|---|---|---|
| - | `primary_key` | `id` | - |
| - | `not_null` | `email` | - |
| - | `unique` | `email` | - |


## Indexes

| Name | Terms | Unique | Origin / details | Predicate |
|---|---|---|---|---|
| `sqlite_autoindex_users_1` | `email` ascending collate `BINARY` | yes | `unique_constraint` | - |


## SQLite

**Kind:** `ordinary`

```sql
CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE
)
```
