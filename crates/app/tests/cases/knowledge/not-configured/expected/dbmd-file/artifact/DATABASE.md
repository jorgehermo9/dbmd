# Database: `app`

## Namespaces

| Name | Comment |
|---|---|
| `main` | - |


## Tables

### `main.orders`

#### Columns

| Column | Type | Nullable | Default | Notes |
|---|---|---|---|---|
| `id` | `INTEGER` | no | - |  |
| `user_id` | `INTEGER` | no | - |  |
| `total_cents` | `INTEGER` | no | - |  |


#### Constraints

| Name | Kind | Columns | Details |
|---|---|---|---|
| - | `primary_key` | `id` | - |
| - | `not_null` | `user_id` | - |
| - | `foreign_key` | `user_id` | references `main.users(id)`; update `no_action`, delete `no_action`; not deferrable |
| - | `not_null` | `total_cents` | - |


#### SQLite

**Kind:** `ordinary`

```sql
CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id),
    total_cents INTEGER NOT NULL
)
```


### `main.users`

#### Columns

| Column | Type | Nullable | Default | Notes |
|---|---|---|---|---|
| `id` | `INTEGER` | no | - |  |
| `email` | `TEXT` | no | - |  |


#### Constraints

| Name | Kind | Columns | Details |
|---|---|---|---|
| - | `primary_key` | `id` | - |
| - | `not_null` | `email` | - |
| - | `unique` | `email` | - |


#### Indexes

| Name | Terms | Unique | Origin / details | Predicate |
|---|---|---|---|---|
| `sqlite_autoindex_users_1` | `email` ascending collate `BINARY` | yes | `unique_constraint` | - |


#### SQLite

**Kind:** `ordinary`

```sql
CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE
)
```


