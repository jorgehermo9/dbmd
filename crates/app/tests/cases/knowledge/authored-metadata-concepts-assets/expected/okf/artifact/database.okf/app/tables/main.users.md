---
type: "SQLite Table"
title: "Customer identities"
tags:
  - "identity"
sources:
  -
    resource: "Catalog metadata from configured dbmd source app (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
"dbmd_content_sha256": "a58cda270e9aac2afc51934b88dc9548cc3d5fb0bb6237f4b5286990362851c6"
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
