---
type: "SQLite Table"
title: "Daily revenue"
tags:
  - "reporting"
sources:
  -
    resource: "Catalog metadata from configured dbmd source analytics (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
"dbmd_content_sha256": "dea965bf88be01a999c126a0ba6a1e7d32f547773884b87d2b32e06fbc4c0a04"
---

# `main.daily_revenue`

## Columns

| Column | Type | Nullable | Default | Notes |
|---|---|---|---|---|
| `day` | `TEXT` | yes | - |  |
| `revenue_cents` | `INTEGER` | no | - |  |


## Constraints

| Name | Kind | Columns | Details |
|---|---|---|---|
| - | `primary_key` | `day` | - |
| - | `not_null` | `revenue_cents` | - |


## Indexes

| Name | Terms | Unique | Origin / details | Predicate |
|---|---|---|---|---|
| `sqlite_autoindex_daily_revenue_1` | `day` ascending collate `BINARY` | yes | `primary_key` | - |


## SQLite

**Kind:** `ordinary`

```sql
CREATE TABLE daily_revenue (
    day TEXT PRIMARY KEY,
    revenue_cents INTEGER NOT NULL
)
```
