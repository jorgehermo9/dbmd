---
type: Metric
title: Active account count
description: Accounts currently enabled within one organization.
tags: [identity, reporting]
status: draft
sources:
  - id: account-policy
    resource: /references/account-policy.md
    title: Account lifecycle policy
    author: team:identity
---

# Definition

Count accounts whose status is `active` for the selected organization. Disabled
accounts are excluded, even though their rows remain in the database.[^account-policy]

The [accounts table](/app/tables/main.accounts.md) stores lifecycle state. The
[active-accounts view](/app/views/main.active_accounts.md) exposes the active
population. Use the [sanctioned computation](/computations/active-accounts.md)
when a numeric answer is required; do not substitute a different definition.

[^account-policy]: [Account lifecycle policy](/references/account-policy.md).
