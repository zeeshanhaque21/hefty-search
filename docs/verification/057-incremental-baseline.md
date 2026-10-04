# Incremental baseline landing

The user explicitly requested merging the available implementation now and continuing the remaining work separately.
This branch starts at abbe816783a265dbb0d9aeb3eb7410e69648b995, excluding subsequent watcher/offline work on PR #1.
This is an incomplete development baseline, not whole-app acceptance or a distribution release.

## Clean-checkout repair

The isolated Treehouse checkout failed inference compilation because crates/inference/models/manifest.json was excluded by the broad models/ ignore rule.
The exact existing pinned manifest is now tracked, with model binaries still ignored.
The readiness message now includes the prepare_models command identifier required by the two existing actionable-error regressions.
No model-loading or verification policy was weakened.

## Executed verification

The coordinator ran cargo test --manifest-path crates/inference/Cargo.toml --locked in this isolated baseline checkout with CARGO_NET_OFFLINE=true and a process-local ORT_LIB_LOCATION.
The six test binaries returned 15/9/7/23/12/0 passed, totaling 66 passing tests and seven explicit ignores.
Correction from the subsequent fresh-context critic: six real_models cases returned early without the selected cache, so the initial total includes six runtime skips.
The missing-model regression executed, but the initial corrupt-model passing status was a soft skip, not executed corruption proof.
The coordinator subsequently selected the real cache explicitly and ran the corruption sample, then all seven real_models cases serially: seven passed, zero soft skips, in 61.13 seconds.
Both actionable-error regressions therefore have actual executed proof; see docs/reviews/006-baseline-clean-checkout.md.
Earlier frontend CI passed exact baseline ancestor abbe816; the new branch requires its own exact CI run before merging.

## Limits and follow-up

Fresh required Muse review remains unavailable due to rate limiting; no substitute or new independent verdict is claimed.
The user-requested incremental merge does not satisfy the full-app gauntlet.
Native rendering, playback, OS keychain acceptance, signed distribution, inaccessible reference states, and Windows runtime remain unverified.
Watcher, runtime network-denial proof, helper-CI changes, and remaining features continue on PR #1.
