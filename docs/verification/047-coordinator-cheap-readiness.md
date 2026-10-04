# Coordinator cheap readiness and count correction

Date: 2026-10-04.

The coordinator first ran many_readiness_polls_on_an_absent_root_stay_not_loaded exactly.
Result: exit zero, one representative passed, 23 filtered cases.
It exercises 100 truthful unloaded status calls without requiring model files.

The explicitly selected real-cache status case then passed with one test, as did the actual pinned-tokenizer digest case.
The status fixture prerequisite now checks each expected regular file and its actual length before constructing the engine.
The read-only cache totals 5014879408 bytes across six expected files.
Those metadata checks establish the test input's presence, not model integrity; the separate tokenizer digest is the executed pinned-byte check.
The ordinary empty-root prerequisite regression rejects empty and nonexistent directories rather than silently passing the opt-in fixture case.

## Correct actual gate counts

The coordinator ran the locked library, unit, preprocess, and URL-policy targets against a selected empty profile root.
It then reran each named integration target separately to avoid misattributing aggregate output.

| Named target | Passed | Explicit ignores |
| --- | --- | --- |
| Library | 15 | 6 |
| unit | 23 | 1 |
| preprocess | 9 | 0 |
| url_policy | 12 | 0 |

Total: 59 passing tests, seven explicit ignored cases, zero failures.
Format and clippy with warnings denied also passed.
The worker's final handoff claimed seventy passing tests by treating preprocess as twenty rather than nine.
The earlier sixty-nine figure had the same eleven-test inflation.
Those totals are not accepted as executed counts.

Comparison with d8794b2 shows twenty unit test functions previously and 24 now, of which one is opt-in.
All nine preprocessing and twelve URL-policy functions remain, and no previous test was removed.
The earlier 56-test gate total was correct, but some reports swapped its twenty-unit/nine-preprocessing labels; those labels have been corrected.

## No polling verification shortcut

Current status inspects loaded-session state and the in-process download registry, not model files or digests.
The coordinator traced is_downloading to an in-process mutex/set lookup.
Unloaded polls return actionable not-loaded messaging without claiming disk verification.
Explicit load and model preparation retain full pinned-byte verification and their missing/checksum failure regressions.
No new full-cache hash benchmark or engine session load ran during the coordinator checks.

The worker discarded a zero block-input metric because it was also zero for a control that actually read files from the page cache.
No zero-I/O claim is derived from that rejected metric.
Source-level absence of model-file reads and actual status behavior are stated separately from OS syscall tracing or native UI performance.

Fresh independent FFI review remains blocked by Muse capacity.
Native rendering/playback, Windows runtime, signed packaging, and whole-app acceptance remain open.
