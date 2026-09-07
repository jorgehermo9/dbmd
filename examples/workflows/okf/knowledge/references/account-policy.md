---
type: Reference
title: Account lifecycle policy
description: The fictional application's rules for account identity and deactivation.
status: draft
tags: [identity, policy]
---

# Definition

An account belongs to exactly one organization. Email identity is unique within
that organization, using case-insensitive comparison. Disabling an account does
not delete its history or move it to another organization.

The [account schema](/app/tables/main.accounts.md) enforces organization
membership, email identity, and the allowed status values. The
[active-account metric](/metrics/active-accounts.md) counts only enabled accounts.

This is illustrative product knowledge for the example, not a claim about a
real organization or a human review.
