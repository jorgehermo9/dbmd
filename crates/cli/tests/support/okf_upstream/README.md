# Upstream OKF consumer

`document.py` is an unchanged copy of
[`okf/src/reference_agent/bundle/document.py`](https://github.com/GoogleCloudPlatform/knowledge-catalog/blob/62432a095456147ee71e70ac6e4dc0d2dea3ac30/okf/src/reference_agent/bundle/document.py)
from GoogleCloudPlatform/knowledge-catalog, revision
`62432a095456147ee71e70ac6e4dc0d2dea3ac30`, under the adjacent Apache 2.0 license.
SHA-256: `2edb22b6796b242f7cc9135b1722a9966052277b2698477b4545148f53990882`.

The Rust end-to-end suite calls the actual upstream parser, validator,
serializer, verification normalizer, trust classifier, and freshness evaluator.
The parser's `validate()` checks only the required `type` field; dbmd's own
renderer and application tests additionally enforce the full producer
contract. Passing this consumer is interoperability evidence, not a claim that
upstream provides a complete OKF validator.

The suite records a limitation of the pinned upstream serializer: it can emit
a multiline quoted scalar containing a standalone `---`, which its own parser
then mistakes for the frontmatter ending. dbmd emits newline escapes, so the
initial consumer parse preserves such identifiers correctly. The harness
reports initial parsing and upstream round-trip failures separately and keeps
the upstream source unchanged.

The harness builds a Docker image through Testcontainers using the committed
Dockerfile. Python is pinned by exact version and multi-platform image digest;
PyYAML is pinned by version and upstream wheel SHA-256 for Linux x86-64 and
ARM64. Docker caches the dependency installation layer. Image provisioning
needs registry/PyPI access on a cold machine; each actual consumer container
runs with networking disabled and receives only copied bundle documents.
No ambient Python, cloud credentials, or LLM services are required.

Run `just test-e2e-okf`. The complete `just test` and `just check` include this
suite; `just test-e2e` remains the local CLI process suite.

When updating the specification pin, retrieve the exact upstream source,
review its behavior changes, update the source checksum and runtime lock as
needed, then rerun the interop suite. Keep assertions and scenario data in Rust;
the embedded Python bridge only transports results from the external consumer.
