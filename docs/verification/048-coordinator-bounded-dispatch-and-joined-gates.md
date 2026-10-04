# Coordinator bounded dispatch and joined gates

Date: 2026-10-04.

The production callback now calls dispatch_media, which acquires its four-request admission permit before creating a worker.
Direct serve_media calls use the same permit set and admitted serving core.
The coordinator first ran dispatch_serves_the_real_wav_bytes_through_the_registered_path exactly.
Result: exit zero, one actual selected-WAV dispatcher case passed, six filtered cases.
Despite its test name, this exercises the shared callback body, not OS webview scheme registration.

## Admission and release

The dispatcher tests park four admitted workers, release 24 additional callers together, and verify no additional workers are spawned.
Overload replies are immediate, bounded 503 responses without source data, private paths, or CORS grants.
The suite covers shared direct-call capacity, repeated cycles, spawn failure, responder panic, and permit release.
An injected spawner that panics before executing the task establishes capacity cleanup but returns no reply; that case is not proof that every arbitrary external spawner panic produces an HTTP response.
The production task's serving panic is caught before a bounded error reply, and failed thread creation is handled separately.
Source-string registration checks remain source-level, not runtime dispatch through an OS webview.

## Updated backend gates, each named explicitly

| Target | Coordinator passed |
| --- | --- |
| Library | 163 |
| backend_e2e | 24 |
| namespace | 6 |
| backend_media_actions | 8 |
| backend_media_protocol | 7 |
| protocol_spike | 4 |
| protocol_dispatch | 7 |

Both exact cheap encrypted persistence cases passed separately with one test each.
The updated background-publication regressions are included in backend_e2e.
Backend cargo fmt --check and clippy with warnings denied both passed.
The earlier redundant-closure lint in the protocol owner's file is repaired without suppression.
No new real-model or ASR/media embedding suite ran.

## Joined native wire checks

The coordinator reran each native probe target after the publication, transcript, readiness, and dispatch changes.
corpus_transport passed one case, media_transport passed nine cases, and transport passed nineteen cases.
Total: 29 production-wrapper cases, zero failures or ignores.
Harness format and clippy with warnings denied passed; the generated original-icon build notice is not a Rust lint failure.
The media URL assertion now selects the documented platform producer shape rather than hard-coding macOS in a cross-platform test.
Windows execution remains unverified.

The gate-selection tests also passed all six cases after actual dispatch and corpus-wire targets were added.
Those six tests validate command selection, not a completed all-phases gate runner.

Current coordinator UI evidence remains 228 unit tests plus one capture skip, twelve browser cases, typecheck, lint, and build passing.
Current inference evidence remains 59 ordinary tests with seven explicit ignores, actual tokenizer pin, cheap readiness prerequisites, format, and clippy passing.
These boundaries are independently rerun but are still not one continuous native webview workflow.

## Remaining acceptance

Native scheme registration is compiled and routed through the tested helper, but runtime webview registration/playback remains unproved.
The desktop remains locked, and required Muse reviewers remain rate-limited without verdicts.
Unsigned bundle generation was attempted next and failed in the ONNX Runtime linker path; its disjoint diagnosis is recorded separately.
No release, native UI parity, OS-keychain round trip, Windows runtime, or whole-app completion is inferred.
