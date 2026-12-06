---
type: "SQLite View"
title: "main.active_accounts"
description: "Active account identities, excluding disabled accounts."
tags:
  - "application"
  - "identity"
  - "reporting"
sources:
  -
    resource: "Catalog metadata from configured dbmd source app (sqlite)"
    id: "dbmd-catalog"
    title: "sqlite catalog"
generated:
  by: "dbmd/0.1.0"
status: "stable"
"dbmd_content_sha256": "86f791fca101794e8ab182256f5b51bb211d536013c51fd57a0770c119267558"
---

# `main.active_accounts`

| Column | Type | Nullable |
|---|---|---|
| `account_id` | `INTEGER` | unknown |
| `organization_id` | `INTEGER` | unknown |
| `email` | `TEXT` | unknown |


```sql
CREATE VIEW active_accounts AS
SELECT account_id, organization_id, email
FROM accounts
WHERE status = 'active'
```
