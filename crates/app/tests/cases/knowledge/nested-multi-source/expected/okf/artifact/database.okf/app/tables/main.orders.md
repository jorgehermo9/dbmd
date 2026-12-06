---
type: "SQLite Table"
title: "Customer orders"
tags:
  - "operational"
sources:
  -
    resource: "Catalog metadata from configured dbmd source app (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
"dbmd_content_sha256": "3becd5774d2d322f65cf2f3276b93239d2c2150598b63ef5cd0ebb73e4763971"
---

# `main.orders`

## Columns

| Column | Type | Nullable | Default | Notes |
|---|---|---|---|---|
| `id` | `INTEGER` | no | - |  |
| `user_id` | `INTEGER` | no | - |  |
| `total_cents` | `INTEGER` | no | - |  |


## Constraints

| Name | Kind | Columns | Details |
|---|---|---|---|
| - | `primary_key` | `id` | - |
| - | `not_null` | `user_id` | - |
| - | `foreign_key` | `user_id` | references `main.users(id)`; update `no_action`, delete `no_action`; not deferrable |
| - | `not_null` | `total_cents` | - |


## SQLite

**Kind:** `ordinary`

```sql
CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id),
    total_cents INTEGER NOT NULL
)
```

## Relationships

- References: [main.users](main.users.md)
