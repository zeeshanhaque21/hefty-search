# Local-first desktop search implementation

Draft implementation of the approved personal-use cross-platform app.
Plans and RFCs live under docs/ and remain versioned with the code.

## Tracking

- Epic: #5
- Real portable inference: #2
- Encrypted index and native integrations: #3
- Search interface: #4
- Audio/video: #6
- Real macOS verification and independent review: #7
- Reference/remaining full parity: #8

## Model routing

Builders use opencode/space-bunny-free.
Independent reviewers use opencode/muse-spark-1.3-contributor-free.
Neither route is replaced with a paid gateway model.

## Evidence

Frontend typecheck, lint, 93 unit/component tests, and web build passed in the coordinator-run [development gate](https://github.com/zeeshanhaque21/hefty-search/blob/71cc194/docs/verification/002-frontend-gate.md).
The later [repair gate](https://github.com/zeeshanhaque21/hefty-search/blob/6d838f7/docs/verification/005-ui-repair-gate.md) passed coordinator-run typecheck, lint, 141 unit/component tests, four browser E2E tests, and web build.
Remote frontend [CI passed](https://github.com/zeeshanhaque21/hefty-search/actions/runs/37193551956) on exact commit 6d838f79dba4bc9713a3dcec9ae34e62a05f0bc5.
Native application build and semantic end-to-end gates remain open.
Initial [independent Muse UI review](https://github.com/zeeshanhaque21/hefty-search/blob/71cc194/docs/reviews/001-ui-review.md) failed with nine defects assigned back to Space Bunny.
The fresh [repair recheck](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/reviews/002-ui-recheck.md) accepts F2-F9 but rejects F1 because an unresolved folder scope still issues an unconstrained search.
The subsequent [fresh scope review](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/reviews/004-ui-scope-refusal.md) accepts F1's refusal and stale-response handling.
All nine original UI correctness findings now have independent acceptance; the [final development gate](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/007-ui-scope-refusal.md) passed coordinator-run typecheck, lint, 151 tests, and web build.
Reference fidelity and native feature gates remain open.
The passing frontend tests do not establish real indexing, native IPC, or semantic retrieval.
The first remote frontend CI run [failed on WIP regression-test type errors](https://github.com/zeeshanhaque21/hefty-search/actions/runs/37191268179); this is historical, not the result of the later passing snapshot.
Fresh [independent inference review](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/reviews/003-inference-review.md) passed real photo/document embeddings, model integrity, unit/preprocessing tests, and seven real-model tests.
Code-level HTTPS host/redirect hardening now passes builder checks, including a real small download, with fresh independent review pending.
The coordinator subsequently passed the [bounded URL-policy suites and real production tokenizer download](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/024-coordinator-download-policy.md); required Muse policy acceptance remains blocked.
The backend builder now reports [154 unit tests, 13 integration tests, real Vision OCR retrieval, and real visual indexing/search](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/012-backend-real-indexing.md).
The atomic partial-settings repair and 14 production-wrapper transport tests now pass builder checks; independent backend acceptance and a launched native app are still required.
The coordinator subsequently passed [158 backend library tests, thirteen integration tests, six namespace tests, and fourteen production-wrapper transport tests](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/018-coordinator-backend-checks.md).
The latest snippet repair passed [161 library tests, fourteen integration tests, and six namespace tests](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/019-unicode-snippet-regression.md) in coordinator execution after reproducing a real Unicode panic.
The later [neutral-image OCR gate](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/020-neutral-image-ocr.md) passed 161 library tests, sixteen integration tests, and six namespace tests in coordinator execution.
The coordinator [compiled the native ARM64 debug executable offline](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/021-native-executable-build.md), but did not launch or bundle it.
Real media extraction is reported, with frame-lifetime repair, independent review, backend search/seek, and tool bundling still open.
The frame-lifetime repair now passed [coordinator-run 79 unit tests, twelve real-fixture tests, and one documentation test](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/023-media-frame-lifetime.md), with no fixture skips and unchanged source hashes.
Timestamped backend media search is active; frontend seek, tool bundling, and independent Muse acceptance remain open.
The completed [round-two UI corrections](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/026-coordinator-panel-checks.md) passed coordinator typecheck, lint, 172 unit tests, five browser E2E tests, and web build.
Inspected captures still show two residual resting-state differences under repair; native-window layout, OS glass, and exact reference parity remain unverified.
Those resting differences are now repaired in builder execution, but the [new coordinator native-size regression](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/027-native-viewport-reproduction.md) fails when filters push results beyond the 460-pixel window; layout repair is active.
The media backend now reports [real timestamped audio and visual-frame retrieval](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/028-timestamped-media-backend-handoff.md), with safe preview/action routing, frontend seek, and latency diagnosis still open.
The [shared resolver and preview metadata repair](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/029-media-preview-routing-handoff.md) now passes builder checks, but the returned source scheme has no handler yet and is not a playback pass.
Bounded media-protocol implementation and measured model-load diagnosis are active; no performance optimization or fresh independent acceptance is claimed.
The standard native viewport subsequently passed coordinator checks with 174 unit tests and eight browser E2E tests, but a [new expanded-metadata regression](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/030-native-layout-coordinator-followup.md) clips result content and is under repair.
Fresh final-panel Muse review remains rate-limited without a verdict.
The source protocol still fails valid requests and is assigned a [fresh topology spike](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/031-media-protocol-spike-boundary.md); returning an encoded URL is not playback acceptance.
The [inference load candidate](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/032-inference-load-profile-handoff.md) reports faster fully verified macOS hashing, but its FFI, earlier backend timing discrepancy, and independent review remain open.
The [coordinator SDK ABI check](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/033-coordinator-digest-abi-preflight.md) passes; compiled Rust/cache-independent streaming regressions are still in progress, and the desktop console remains locked.
Frontend CI on WIP ff8da6c [failed typecheck](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/034-wip-frontend-ci-failure.md) after the coordinator left an unused parameter in the strengthened hit-test helper; repair is active and no current CI pass is claimed.
The helper and expanded metadata are now repaired and pass [coordinator 174 unit tests, nine browser E2E tests, typecheck, lint, and build](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/035-coordinator-expanded-metadata-checks.md); a later exact-commit remote run is still needed.
The [compiled ABI and streaming digest handoff](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/036-digest-streaming-handoff.md) passes builder checks, while a remaining model-dependent ordinary test is being isolated behind explicit opt-in.
The opt-in repair now passes [coordinator real pinned-input verification, 56 ordinary tests, explicit missing-cache refusal, whole-text-spec verification, format, and clippy](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/037-coordinator-digest-cache-gates.md); fresh Muse FFI review is requested without an inferred verdict.
Frontend media URL/poster/player integration is active and must distinguish real browser decoding from still-unverified native protocol and desktop behavior.
The fresh required Muse digest review also returned a rate-limit error, without a verdict or reset time; no reviewer substitution or shipping acceptance is inferred.
A disjoint [native metadata transport probe](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/038-media-transport-probe-assignment.md) is strengthening scalar-handler coverage and validating timed preview fields through the production wrapper; this is not native playback acceptance.
Coordinator checks now pass [real browser decoding/seek and 209 unit tests plus twelve browser cases](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/039-coordinator-media-playback-checks.md), [selected-WAV protocol helpers and scoped rescan/transcript regressions](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/040-coordinator-protocol-and-index-checks.md), and [28 strengthened production-wrapper transport tests](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/041-coordinator-media-transport-checks.md).
Production thread admission and backend/frontend corpus publication revisions are [active follow-ups](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/042-corpus-revision-and-dispatch-assignment.md), not inherited passing gates.
The helper, browser, and IPC checks are separate boundaries and do not constitute a continuous native playback E2E or fresh independent acceptance.
Exact WIP 0376dc9 [fails the newly added corpus-refresh component regression](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/043-in-progress-revision-ci.md); implementation is active and the earlier media slice pass does not cover that snapshot.
The revision receiver subsequently passed builder checks, but [fully idle observation and cheap unloaded readiness polling](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/044-idle-refresh-and-readiness-boundary.md) still require their assigned fixes; neither is claimed as completed native freshness.
Fresh backend/download critics are rate-limited, and native window inspection requires the locked macOS console to be unlocked.
The [progress page](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/progress.html) and [implementation status](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/STATUS.md) track open gates.

## Explicit limits

Windows runtime validation is deferred by the user, not passed.
Exact reference appearance is unverified while installed Hefty activation is blocked.
No proprietary app/model assets or licence bypass are included.
This PR does not close the epic until all required gates pass.
