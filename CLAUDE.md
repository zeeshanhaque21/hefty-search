# Project verification reminders

Follow AGENTS.md and the current docs/CONTRACTS.md and docs/ACCEPTANCE.md.
An unknown or ambiguous folder scope must stop search, clear stale results, and invalidate prior responses; displaying an error beside unconstrained results is not refusal.
Scope regressions must assert zero backend search calls as well as visible state, not merely a banner.
Backend helper tests and synthetic browser tests do not prove Tauri IPC argument compatibility; validate actual frontend envelopes through production deserialization.
Record executed test counts, not builder estimates, and distinguish written tests from tests that compiled and ran.
Snippet matches found in a transformed string must map offsets back to the original string before slicing; UTF-8 character-boundary snapping alone does not fix length-changing lowercase expansion.
Keep the real indexed-file regression with repeated U+0130 characters and a trailing marker, not only ASCII helper tests.
Extracted frame paths must stay readable after extraction returns and throughout embedding; result-owned leases must survive clones and clean up only their verified owned directories.
Validate the default extraction configuration, not just an explicit durable-output workaround.
An upstream LFS digest and linked ETag for the same object are consistency metadata, not independent trust sources or independent reviews.
Real-fixture gates must inspect skip output and verify the selected source hashes; an early-return test can be counted as passed by Cargo without having exercised media recognition.
For inference real_models gates, set HEFTY_INFERENCE_MODELS to the explicitly selected cache and require zero SKIPPED lines; nested worktrees can exceed the test's six-parent cache discovery bound.
Transport tests must register each production command they claim to exercise and assert an actual handler or binder outcome; an unknown-command error is never binding proof.
Use published folder identifiers, not hashes invented from a caller's noncanonical path spelling, and reconcile missing records within the scanned root rather than across all selected roots.
Bound protocol admission before spawning workers; a permit acquired inside a newly created thread bounds serving work but not thread creation.
Treat viewport geometry and paint visibility separately: unchanged bounds can still be obscured by overlays, and getBoundingClientRect alone can describe hidden details content.
Do not compare synthetic digest fixtures to real model pins, and keep cache-dependent verification explicitly opt-in while preserving loud failure when selected without its cache.
Map Cargo result counts to named targets or rerun each target separately; do not infer target names from result-line order or reuse an earlier target's count in a new total.
A regression must use the actual shared production path it claims to protect; a test-local copied closure can stay green after the real guard is removed.
Confirm that removing the relevant production behavior makes its regression fail, and state separately any ordering property established only by source inspection.
Do not commit machine-specific ORT cache paths in global Cargo configuration; scope an explicitly selected runtime location to the native build subprocess.
Validate inherited build configuration as well as explicit flags, and reject unsupported target options rather than silently building the host.
