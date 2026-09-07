---
type: Attested Computation
title: Count active accounts for an organization
description: A fixed, parameterized SQLite computation for the active-account metric.
runtime: sqlite
status: draft
parameters:
  - name: organization_id
    type: integer
    required: true
computation: /references/computations/active-accounts.sql
executor:
  resource: /references/run-computation.md
  receipt: [executed_sql, parameters, result]
sources:
  - resource: /metrics/active-accounts.md
    title: Active account count
---

# Definition

This contract packages the [SQL computation](/references/computations/active-accounts.sql)
for the [active-account metric](/metrics/active-accounts.md). Supply only the
declared organization identifier; keep the reviewed SQL unchanged.

The example intentionally has no verification event or attester. A consuming
system must arrange execution and independent attestation before claiming a
verified answer. `dbmd render` and `dbmd verify` never execute this computation.
