# Merged baseline and continuation

## Landed baseline

PR #9 merged the isolated development baseline into main at 896dc9d607cf2d431d5940ea93e9f85aa8f19687.
The merge API required exact head ce25a12b213a1689f4a3578d60884d620088c4dc, after the coordinator verified a clean mergeable state and passing frontend CI.
The branch API independently confirms main points to that merge commit.
PR #1 retains the watcher/offline/helper continuation, not the original baseline delivery gate.
The baseline initially had 66 passing libtest statuses and seven explicit ignores; subsequent review found six of those statuses were runtime skips.
The coordinator then explicitly selected cached models and passed all seven real_models cases, with no soft skips, including the actual corruption regression.
See docs/reviews/006-baseline-clean-checkout.md for the preserved review and correction.
Logged-in ego-browser space 12 showed the complete PR body with explicit incomplete-app limits and no broken evidence images; the new baseline body contains no images.
No-mistakes remains uninitialized, so no pipeline pass is claimed.

## Coordinator continuation checks

The representative real OS watcher edit reached search without manual refresh, passing one test with ten filtered out.
The subsequent full watcher suite passed eleven tests, zero failed.
These checks ran against current continuation source before further watcher changes, using .local/corpus-revision/target and .local/watchers/tmp.
Watcher ancestor/private-directory behavior, in-flight revocation, and persisted restart remain unproven follow-up cases.

The coordinator ran scripts/verification/network_denied_inference.py with explicitly selected models and .local/offline-inference/fixtures roots.
The literal sandbox profile was (version 1)(allow default)(deny network*).
The live loopback control succeeded without the profile; the denied child exited 1 without reaching the marker, with server hits increasing only from 0 to 1.
The real test then passed under that same profile after verifying all six pinned files from full bytes.
Both fixture documents and the query produced real finite nonzero 768-dimensional vectors.
The invoice fixture scored 0.5793 versus 0.2916 for the other fixture, margin 0.2877, in one ordinal sample.
Fixture bytes were unchanged, and the test passed in 8.99 seconds.
This proves core cached semantic inference only, not whole-app offline behavior, ASR, native rendering, or encrypted indexing.

Coordinator native build-helper logic passed 22 tests, and gate-isolation logic passed six tests.
Portable bundle-checker logic passed 25 tests, and offline-launcher policy tests passed 18; mocked policy success is not a native bundle or runtime proof.
Exact Ubuntu CI passed continuation fb640171e9d2366be70a7b557c24dcf9a3c6f96a in run 37222307084, including the new Native script logic tests step.

The persistent Backpack slice is assigned to a separate leased worktree on feat/persistent-backpack, with issue #10 and draft PR #11.
Its representative actual selected-file persistence/reopen test must precede broad gates and a fresh-context critic.

## Model instruction

The latest Muse attempt failed with OpenCode's free tier can only be used from within OpenCode, with no review verdict.
The user then explicitly requested Space Bunny subagents.
Builders and fresh-context critics now use opencode/space-bunny-free, overriding the earlier Muse model requirement.
Same-model fresh-context review must not be described as cross-model acceptance.
No whole-app gate has been accepted by changing the reviewer model.

## Incremental delivery self-check

| Axis | Score | Evidence / next improvement |
| --- | --- | --- |
| Accuracy | 4 | Exact merge SHA and CI verified; initial soft-skip count corrected, then actual model tests executed. |
| Completeness | 3 | Requested baseline is merged, but watcher privacy, persistent Backpack, native GUI and full-app scope remain active. |
| Clarity | 4 | Current status separates merged baseline and follow-up PRs; historical reports still require their dated boundaries. |
| Actionability | 4 | Main contains delivered code; issues #10 and PRs #1/#11 identify bounded continuation work. |
| Conciseness | 4 | User updates stay short; detailed evidence is kept in versioned files. |

Overall: 3.8/5 for this delivery checkpoint, not the unfinished application's quality.
Priority improvement: close one complete real representative in each active slice, obtain fresh-context criticism, and land accepted slices incrementally.
The user should agree that baseline delivery is now resolved, while full implementation is still incomplete.

## Native preflight and aftercare

The latest ioreg preflight reports IOConsoleLocked=No, with no CGSSessionScreenIsLocked token found.
This is a changed environment preflight, not a native GUI pass.
An isolated native test-only lane owns .local/native-live/ and docs/verification/061-native-live-inspection.md, using the previously built artifact rather than current in-progress source.
Logged-in ego-browser aftercare verified PR #1's three images loaded at 1440x900, 720x460 and 1440x900, and PR #11's scoped body appeared without image links.
