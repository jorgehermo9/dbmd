---
type: Playbook
title: Execute the active-account computation
description: Consumer responsibilities for a read-only parameterized query and receipt.
status: draft
---

# Instructions

1. Read the [computation contract](/computations/active-accounts.md) and the exact
   [SQL asset](/references/computations/active-accounts.sql).
2. Open the example SQLite database read-only and bind `organization_id` as an
   integer through the database driver's parameter API. Do not interpolate SQL.
3. Execute the unchanged query and return the executed SQL, bound parameters,
   and result as the receipt declared by the contract.
4. Treat the answer as unverified unless a separate deterministic attester checks
   the receipt and the consumer's own evidence policy is satisfied.

These instructions belong to an OKF consumer. dbmd only packages them.
