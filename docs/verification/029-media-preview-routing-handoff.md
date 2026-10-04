# Media preview and action routing handoff

Date: 2026-10-04.

Space Bunny reproduced timed result identifiers failing the shared action resolver, then repaired that resolver for both bare records and store-owned timed occurrences.
Ordinal syntax alone does not grant access: the encrypted occurrence must exist and belong to the resolved source record.
The worker reports malformed identifiers, missing or quarantined records, and removed folders refusing preview access.
No real Finder or external-player action was invoked; the shared resolver and command implementations are the tested seams.

Preview metadata now includes optional timestampSeconds and thumbnailUrl fields.
The frame thumbnail is a bounded data URL read from encrypted cached bytes, without transcription or frame decoding on preview.
The worker also repaired audio/video duration being formatted as a 1970 creation date.
These fields are additive backend output; the frontend has not yet implemented or validated media playback against them.

## Builder-executed counts

The worker reports 163 library tests, sixteen integration tests, six namespace tests, five new media action tests, two media store cases, and two profiling cases passing.
Format and clippy with warnings denied returned exit zero.
The unchanged expensive real audio/video semantic tests, media-crate suite, frontend tests, and transport probe were not repeated for this repair.
The coordinator has not yet independently rerun these new backend action cases.
Persistent evidence is .local/backend-media/preview-handoff.json and logs 120 through 138.

## Protocol remains incomplete

The preview currently returns a hefty-media URL, but no URI handler was implemented in this handoff.
A successful preview envelope containing an unusable source URL is not a playback feature pass.
Coordinator source inspection also found direct interpolation of recordId#ordinal into the URL path, where an unescaped hash can become a fragment instead of reaching the resolver.
That URL issue requires a real request regression, correct opaque-ID encoding, and platform-appropriate addressing.

Space Bunny is now implementing the previously assigned bounded media protocol and its security tests rather than deferring the handler.
The handler must resolve only indexed selected-root source IDs on each request, support bounded valid byte ranges, reject malformed or unauthorized requests, and avoid broad filesystem asset permissions.
It remains WIP until runnable proof and required independent review; no release is authorized by these implementation assignments.

## Latency observations

The measured profile recorded engine construction at zero milliseconds, model loading at 255981 milliseconds, and one 768-dimensional document embedding at sixteen milliseconds.
Media decode/transcription took 7005, 7447, and 8223 milliseconds in the recorded samples.
The profile process total was 501110 milliseconds, with roughly 230 seconds not attributed to the measured seams.
Resident memory pressure is a hypothesis, not a demonstrated explanation for that residual time.
The earlier hypothesis that backend test-state construction eagerly loaded all models was rejected.

An independently owned inference worker is now measuring verification, session construction, and teardown under a bounded diagnostic budget.
No optimization default has been promoted, integrity checks have not been relaxed, and model readiness has not been falsified to improve timings.
The protocol worker is restricted to cheap tests while that profiling runs, avoiding another expensive inference or ASR timing run.

Frontend seek, native-window behavior, bundled tools, Windows runtime, and required Muse acceptance remain open.
