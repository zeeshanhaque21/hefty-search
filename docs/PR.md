# Local-first desktop search implementation

Draft personal-use cross-platform implementation, not a completed or independently accepted app.
Plans, contracts, history, and runnable evidence remain versioned under docs/.

## Tracking

- Epic: #5
- Portable inference: #2
- Encrypted index/native integrations: #3
- Search interface: #4
- Audio/video: #6
- Native verification/independent review: #7
- Reference/remaining parity: #8

Builders use opencode/space-bunny-free; required independent critics use opencode/muse-spark-1.3-contributor-free.
Rate-limited reviewers are not substituted.

## Current executed evidence

| Boundary | Coordinator result | Evidence |
| --- | --- | --- |
| Browser media/UI | Real MP4/WAV workflows and fully idle publication refresh; 228 unit tests plus one capture skip, twelve browser cases, typecheck, lint, and build passed | [Browser/freshness checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/046-corpus-publication-and-idle-rerun.md) |
| Backend helper/index | Actual selected-WAV equality/ranges; 163 library, twenty-four indexing, eight preview/action, seven protocol, six namespace, four spike, seven dispatcher, and two cheap persistence cases passed | [Joined backend checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/048-coordinator-bounded-dispatch-and-joined-gates.md) |
| Native command wire | Nineteen transport, nine media, and one corpus case passed under MockRuntime; selected transcript and publication asserted | [29 wrapper checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/048-coordinator-bounded-dispatch-and-joined-gates.md) |
| Digest/readiness | Actual pinned tokenizer, cheap truthful status, 59 ordinary tests with seven explicit ignores, cache refusal/prerequisites, format, and clippy passed | [Corrected integrity/readiness checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/047-coordinator-cheap-readiness.md) |

These are complementary helper, browser, and serialization boundaries, not a continuous native playback E2E.
Original selected-source hashes remain unchanged.
The generated fixture manifest's single fourteen-second duration does not describe the WAV, whose measured duration is 8.761438 seconds.

## Active work and current CI

Production protocol admission is now acquired before spawn, with coordinator burst/capacity checks passing.
Backend corpusRevision publication, fully idle scope-safe refresh, cheap readiness, and the updated native wrapper targets pass their [joined coordinator gates](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/048-coordinator-bounded-dispatch-and-joined-gates.md).
Publication revisions are not filesystem watchers or persisted clocks.
The original ONNX Runtime link failure is repaired with an explicitly selected existing cache input; a real unsigned ARM64 app passes [21 coordinator structural checks and 24 checker regressions](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/051-native-artifact-structure-and-portable-build.md).
The developer-local global override is removed, while helper validation and the final exact-source build remain pending.
Publication ordering also needs [corrected production-path regression proof](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/052-publication-regression-proof-gap.md), not the test-local copied algorithm.

Exact f61caf9 [frontend CI passes](https://github.com/zeeshanhaque21/hefty-search/actions/runs/37217853124), superseding the historical 0376dc9 regression failure.
That workflow does not validate native packaging, ongoing publication-ordering work, or independent acceptance.
Later checkpoints must be judged by their own workflow result.

## Independent review and history

All nine original UI correctness findings have [fresh Muse acceptance](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/reviews/004-ui-scope-refusal.md).
The original [inference core review](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/reviews/003-inference-review.md) passed real embeddings and model integrity before the new macOS digest FFI candidate.
Neither verdict covers subsequent changes automatically.
Fresh backend, downloader, media, final-panel, and digest-FFI reviews returned rate-limit errors without verdicts or reset times.
The [latest required Muse digest/readiness request](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/reviews/005-digest-readiness-review.md) also returned only a rate-limit error.
Coordinator checks are not substituted for those required reviews.
Earlier failures and passes remain in [verification history](https://github.com/zeeshanhaque21/hefty-search/tree/feat/desktop-search/docs/verification).

## Explicit limits

The macOS console remains locked and installed reference activation is blocked.
Native webview playback, OS glass, isolated OS-keychain round trip, offline network-denied inference, signed packaging, bundled media tools, automatic watchers, people search, persistent Backpack, additional formats, and other full-parity gates remain open.
Windows portability is required; Windows runtime validation is deferred by the user, not passed.
The no-mistakes repo is not initialized, so no pipeline pass is claimed.
The native error envelope currently uses kind/action rather than every planned code/retryable field; that contract gap remains recorded.
No proprietary app/model assets, licensing bypass, or personal-file inspection are included.

The [progress page](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/progress.html) and [canonical status](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/STATUS.md) track current gates.
This draft PR does not close the epic or claim whole-app completion.
