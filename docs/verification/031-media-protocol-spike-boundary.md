# Media protocol diagnostic spike boundary

Date: 2026-10-04.

The protocol builder reports two passing cases out of six, with valid selected-source requests still returning 404.
It did not register the handler, enable media CSP, or complete asynchronous byte serving.
No full backend, clippy, or final format pass is claimed for this failed protocol slice.
The passing URL regression preserves timed identifiers through percent-encoded hash characters; that repair alone is not source delivery.

## Source-level fixture hypothesis

Coordinator graph inspection found the protocol test helper canonicalizing the library directory and using it as the encrypted record's source path.
The actual clip.wav path returned by write_wav was discarded by the positive test.
That is a source-level hypothesis for the valid-request 404, not a reproduced runtime cause yet.
The helper also writes arbitrary bytes under a .wav name, which is useful for a byte-serving unit test but does not constitute a valid playback deliverable.

A fresh-context Space Bunny builder owns the diagnostic spike and protocol completion.
It must compare the same selected bytes through a directory-backed record and a correctly file-backed record, retaining directory refusal and selected-root security controls.
If the corrected regular-file topology still fails, it must identify the exact rejecting guard before any permission or path-policy change.
This is the debug-spike response to the failed repair loop, not a third speculative authorization fix.

The representative completion gate uses a real selected fixture WAV and verifies delivered source bytes before broader protocol checks.
Only after that must the builder finish bounded GET/HEAD/range delivery, correct platform-specific encoded URLs, production registration, and narrow CSP permissions.
No broad filesystem access, model load, ASR rerun, or release is authorized by this assignment.
The inference profiler and frontend expanded-metadata repair retain separate ownership.

Prior failed evidence remains .local/backend-media/protocol-handoff.json and logs 140 through 150.
New spike evidence belongs under .local/protocol-spike/.
Playback, frontend seek, Windows execution, native GUI behavior, and required Muse acceptance remain unverified.
