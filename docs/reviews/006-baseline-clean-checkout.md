# Space Bunny clean-checkout baseline review

Fresh-context Space Bunny critic reviewed only ce25a12's .gitignore, pinned manifest, and readiness-message changes.
Scoped verdict: PASS, not whole-app or cross-model acceptance.
The critic's report-file write was denied by the harness; the coordinator preserved its delivered findings here.

## Critic-executed proof

The baseline tracks only manifest.json within crates/inference/models.
The manifest was not ignored, while seven sampled binary/tokenizer/config paths remained ignored, including nested model paths.
The committed manifest, baseline working copy, and original source manifest were byte-identical.
Six pinned file specifications had valid digest/revision structure, Apache-2.0 licenses, and a total of 5,014,879,408 bytes.
The critic independently reproduced libtest's 66 passing statuses and seven explicit ignores using its isolated target directory.
The readiness change only inserted the prepare_models identifier, and the cheap readiness policy regression passed.
PR #9's exact frontend check passed.

## Evidence-count correction

The critic found six real_models tests return early without selected cached models, while libtest reports them as passing.
Therefore the initial isolated-baseline ordinary run was 66 passing statuses, including six runtime skips, plus seven explicit ignores.
That initial run alone did not execute real embedding inference or the cache-dependent corrupt-file assertion.
This is a pre-existing test-reporting weakness, not a defect introduced by ce25a12.

The coordinator subsequently set HEFTY_INFERENCE_MODELS to the explicitly selected existing models cache.
First the actual pinned-tokenizer corruption regression executed and passed, reporting the expected checksum mismatch.
Then all seven real_models tests ran serially in the exact isolated baseline checkout and passed with zero SKIPPED lines in 61.13 seconds.
Actual text dimensions were 768, with matching/unrelated cosines 0.5014/0.3584.
Actual visual dimensions were 1152, with matching/unrelated cosines 0.1762/-0.0321.
This closes the missing actual-model execution evidence without treating the initial soft skips as semantic proof.
The separate continuation runtime network-denial test remains a distinct one-test core-inference gate.

## Limits

Seven explicit ignored tests were not executed by this review.
No native GUI, Windows runtime, OS keychain, reference parity, signed release, or full-app acceptance is claimed.
Reviewer and builders use the same model with separate contexts, per the user's latest instruction.
