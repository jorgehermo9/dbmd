# ADR-0006: Separate Artifact Format from Destination

Status: accepted

Date: 2026-09-05

## Context

The original output configuration combined file organization and path. A path
could therefore continue to look like a file after changing to directory
layout, and a renderer-facing byte buffer erased the fact that every current
document is valid UTF-8 text.

Adding Open Knowledge Format makes the distinction structural. OKF v0.2 is a
versioned directory bundle with reserved indexes and typed concepts. It cannot
honestly be represented as another native layout toggle, and its external
version contract should not imply that flexible native dbmd Markdown has the
same compatibility promise.

## Decision

Project configuration declares a format and destination separately inside the
one canonical artifact:

```toml
[artifact]
format = { kind = "dbmd", source_layout = "auto" }
destination = { file = "DATABASE.md" }
```

A destination pairs physical shape and path by declaring exactly one of `file`
or `directory`. A format owns compatible shapes, internal organization, and any
external version. Native dbmd is intentionally unversioned and accepts both
shapes. OKF requires exact version `0.2` and a directory destination. Resolution
produces a closed native-file, native-directory, or OKF-bundle plan before
database connection.

Template execution and text-format assembly use `String`. The final artifact
wraps each file as explicit text or binary content. Filesystem materialization
and verification operate on exact byte views and never decode bytes lossily.

Backend render mappings attach a semantic concept type to every object
manifest. OKF assembly, rather than templates, adds required version and type
frontmatter so custom presentation cannot remove format conformance.

## Consequences

- Shape and path change together in committed configuration.
- Invalid format/version/destination combinations fail during local preflight.
- Native Markdown does not acquire an artificial compatibility version.
- OKF support can preserve backend-specific Markdown while conforming to its
  reserved-file and frontmatter rules.
- The writer and verifier are ready for future binary or mixed-media formats
  without weakening text-format invariants.
- The old `[output]` configuration is rejected; early development does not
  carry a compatibility translation.

## Alternatives considered

### Put layout and path in independent fields

Rejected because changing one can leave the other nonsensical and compatibility
must still be rediscovered later.

### Put destination inside every format variant

Rejected because filesystem location and replacement policy belong to the
artifact boundary, while the format should own only compatible shape and
organization.

### Version every format or provide `latest`

Rejected because native dbmd is deliberately flexible and `latest` would make
committed output change when the binary changes its external-format default.

### Use `String` for the final artifact boundary

Rejected because filesystems and exact verification operate on bytes and future
formats may contain PNG or other binary files.
