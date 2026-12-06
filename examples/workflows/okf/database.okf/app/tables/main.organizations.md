---
type: "SQLite Table"
title: "main.organizations"
tags:
  - "application"
  - "identity"
sources:
  -
    resource: "Catalog metadata from configured dbmd source app (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
status: "stable"
"dbmd_content_sha256": "128f2b9988791b5e028e232f63ae8b2cb3eb03ef53bafd8ef751282167ed9b21"
---

# `main.organizations`

## Columns

| Column | Type | Nullable | Default | Notes |
|---|---|---|---|---|
| `organization_id` | `INTEGER` | no | - |  |
| `slug` | `TEXT` | no | - |  |
| `name` | `TEXT` | no | - |  |


## Constraints

| Name | Kind | Columns | Details |
|---|---|---|---|
| - | `primary_key` | `organization_id` | - |
| - | `not_null` | `slug` | - |
| - | `unique` | `slug` | - |
| - | `not_null` | `name` | - |


## Indexes

| Name | Terms | Unique | Origin / details | Predicate |
|---|---|---|---|---|
| `sqlite_autoindex_organizations_1` | `slug` ascending collate `BINARY` | yes | `unique_constraint` | - |


## SQLite

**Kind:** `ordinary`

Strict table.

```sql
CREATE TABLE organizations (
    organization_id INTEGER PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL
) STRICT
```
