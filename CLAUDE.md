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
