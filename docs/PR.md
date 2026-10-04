# Local-first desktop search implementation

Follow-up to the development baseline merged in [PR #9](https://github.com/zeeshanhaque21/hefty-search/pull/9), not a completed or independently accepted app.
Plans, contracts, history, and runnable evidence remain versioned under docs/.

## Tracking

- Epic: #5
- Portable inference: #2
- Encrypted index/native integrations: #3
- Search interface: #4
- Audio/video: #6
- Native verification/independent review: #7
- Reference/remaining parity: #8
- Watcher alias-topology repair: #14

The user's latest instruction selects opencode/space-bunny-free for builders and separate fresh-context critics.
This is independent-context review, not cross-model acceptance.

## Current executed evidence

| Boundary | Coordinator result | Evidence |
| --- | --- | --- |
| Browser media/UI | Real MP4/WAV workflows, settled captures, idle refresh; 228 unit tests plus one capture skip, twelve browser cases, typecheck, lint, and build passed | [Settled browser checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/054-coordinator-settled-browser-evidence.md) |
| Backend helper/index | 165 library, twenty-five indexing, eight preview/action, seven protocol, six namespace, four spike, and seven dispatcher cases passed; production guard falsifier now exercises shared helper | [Production publication checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/053-coordinator-production-publication-and-native-build.md) |
| Native command wire | Nineteen transport, nine media, and one corpus case passed under MockRuntime; selected transcript and publication asserted | [29 wrapper checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/048-coordinator-bounded-dispatch-and-joined-gates.md) |
| Digest/readiness | Actual pinned tokenizer, cheap truthful status, 59 ordinary tests with seven explicit ignores, cache refusal/prerequisites, format, and clippy passed | [Corrected integrity/readiness checks](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/047-coordinator-cheap-readiness.md) |
| macOS debug bundle | Actual current-source unsigned ARM64 app built; 21 structural, 24 checker, and 22 helper cases passed; app never launched | [Actual build boundary](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/053-coordinator-production-publication-and-native-build.md) |

These are complementary helper, browser, and serialization boundaries, not a continuous native playback E2E.
Original selected-source hashes remain unchanged.
The generated fixture manifest's single fourteen-second duration does not describe the WAV, whose measured duration is 8.761438 seconds.

## Browser captures

Real MP4/WAV decoding with visibly synthetic metadata, not native playback or reference parity.

![Settled browser video occurrence at seven seconds](https://github.com/zeeshanhaque21/hefty-search/blob/d49171dd5f8415e1de0b73bf097c216d39676646/docs/evidence/browser-media/video-occurrence.png?raw=true)

![Compact 720 by 460 browser media preview](https://github.com/zeeshanhaque21/hefty-search/blob/d49171dd5f8415e1de0b73bf097c216d39676646/docs/evidence/browser-media/compact-720x460.png?raw=true)

![Browser audio playback after a real user click](https://github.com/zeeshanhaque21/hefty-search/blob/d49171dd5f8415e1de0b73bf097c216d39676646/docs/evidence/browser-media/audio-user-playback.png?raw=true)

## Active work and current CI

The baseline is merged at 896dc9d; this PR contains only the follow-up delta after main is incorporated.
Coordinator real OS edit-to-search and eleven watcher cases pass.
Coordinator runtime network-denied cached inference passes one real semantic test with a successful live-control denial.
Those narrow results and remaining watcher/privacy/native limits are recorded in docs/verification/058-merged-baseline-and-continuation.md.
Exact fb64017 [Ubuntu frontend/helper CI passes](https://github.com/zeeshanhaque21/hefty-search/actions/runs/37222307084), including the new Native script logic tests step.
The fresh-context Space Bunny baseline critic passed ce25a12 and identified six initial model soft skips; the coordinator then passed all seven real_models cases against selected cache with zero skips.
Persistent Backpack proceeds separately in [PR #11](https://github.com/zeeshanhaque21/hefty-search/pull/11), tracked by issue #10.
Coordinator's non-aliased temporary-root run passed three privacy/reopen/in-flight representatives and 17 watcher, 165 library, 25 indexing, six namespace and eight action cases.
That topology-specific run does not cover the subsequently reproduced alias failures below.
Historical native-artifact startup exposed no accessible window, so GUI search/rendering remain unverified; launch/fallback repairs proceed in [PR #13](https://github.com/zeeshanhaque21/hefty-search/pull/13), tracked by issue #12.
Fresh-context watcher review returned FAIL under aliased temporary-root topology; coordinator paired production tests reproduce the private-data exclusion and reopen failures.
The watcher merge is held until repair and fresh re-review; the earlier seventeen-pass run covers only its stated non-aliased topology.

Production protocol admission is now acquired before spawn, with coordinator burst/capacity checks passing.
Backend corpusRevision publication, fully idle scope-safe refresh, cheap readiness, and the updated native wrapper targets pass their [joined coordinator gates](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/048-coordinator-bounded-dispatch-and-joined-gates.md).
Publication revisions are not filesystem watchers or persisted clocks.
The developer-local global override is removed; the current-source app builds using an explicit existing runtime cache input.
The copied publication regression is replaced by the actual shared pipeline; its guard-removal falsifier passes, while before-load acquisition is source-inspected rather than dynamically forced.
Automatic watchers, native runtime acceptance, and required independent reviews remain open.
Selected-library OS watchers and actual network-denied inference validation are [active disjoint slices](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/verification/055-pinned-pr-images-and-next-native-gates.md), not inherited passing gates.

Exact abbe816 [frontend CI passes](https://github.com/zeeshanhaque21/hefty-search/actions/runs/37219702402), including the committed evidence checkpoint and superseding the historical 0376dc9 failure.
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
Native webview playback, OS glass, isolated OS-keychain round trip, whole-app offline behavior, signed packaging, bundled media tools, watcher privacy/restart completion, people search, persistent Backpack, additional formats, and other full-parity gates remain open.
Windows portability is required; Windows runtime validation is deferred by the user, not passed.
The no-mistakes repo is not initialized, so no pipeline pass is claimed.
The native error envelope currently uses kind/action rather than every planned code/retryable field; that contract gap remains recorded.
No proprietary app/model assets, licensing bypass, or personal-file inspection are included.

The [progress page](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/progress.html) and [canonical status](https://github.com/zeeshanhaque21/hefty-search/blob/feat/desktop-search/docs/STATUS.md) track current gates.
This draft PR does not close the epic or claim whole-app completion.
