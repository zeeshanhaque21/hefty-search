# Verified download hardening handoff

Date: 2026-10-04.

The fresh Space Bunny worker reports the bounded downloader-hardening gates green.
It reproduced one remaining IPv6-refusal test failure before repairing the reason and removing an unused variable.
The dependency manifest and lockfile did not change.
Guessed CDN region labels were removed; the allowed region label us was observed in actual redirects for the pinned files.

## Builder-executed checks

Format, all-target check, and clippy with warnings denied passed.
The test run passed ten library tests, nine unit tests, twenty preprocessing tests, and twelve URL-policy tests; one live test is deliberately ignored in the ordinary run.
The live test was then invoked explicitly and passed using production download_one and its custom reqwest redirect policy.
It downloaded a 711649-byte public Arctic tokenizer with SHA-256 91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854, matching the pinned manifest.
No partial file remained and no real model cache bytes were mutated.

Unsafe initial URL and redirect fixtures recorded zero destination connections, with a direct connection control proving the counter could detect a connection.
The redirect fixture used local HTTP under a test-only seam; hostile live TLS was not contacted.
HTTPS downgrade, credentials, lookalike hosts, ports, hop limits, and signed-query redaction were covered by policy tests.
The existing full-model suite was not repeated.

Fresh independent Muse download-policy review is active.
This handoff does not supersede that independent verdict or establish native application offline behavior.
Persistent evidence is in .local/inference/hardening/handoff.json and logs 01 through 24.
