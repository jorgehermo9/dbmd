---
type: "SQLite Table"
title: "main.orders"
sources:
  -
    resource: "Catalog metadata from configured dbmd source app (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
"dbmd_content_sha256": "8bf4feac2ea839fddf96724e0e81d329eba7a8059f514baf0ceccd14ef5f9f0f"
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
