# Publication regression proof gap

Date: 2026-10-04.

The publication owner reports a shared serialization guard acquired before the real store snapshot in both foreground and background publication pipelines.
It reports 164 library and twenty-five indexing cases passing after that change.
The coordinator has not accepted those reported ordering tests as complete production regression proof.

Source inspection of an_older_prebuilt_corpus_must_not_replace_a_newer_one found a test-local publish_gated closure rather than the actual publisher.
That closure accepts already loaded records and later receives a fresh snapshot loaded outside the closure.
Its stale-snapshot control establishes that a stale index can resurrect a phantom result, but not that removing the actual production guard makes the test fail.
The concurrent entrypoint test does exercise production calls but does not force the dangerous interleaving.

The owner now must run a falsifier against actual production guard acquisition, replace the copied publication path with a shared production snapshot/build/install seam, and prove both guarded admission and current-store results through that seam.
Any controlled test builder or boundary hook must be private and must not introduce a second production algorithm or exposed test API.
Failure-path cleanup must join/release controlled workers rather than leaving a hung regression.

The source fix may be sound; this report identifies the insufficient regression boundary, not a claim that the current fixed production pipeline is observed to resurrect results.
The earlier helper, UI, native wrapper, and ordinary backend checks remain their recorded executed boundaries.
New ordering acceptance is withheld pending the corrected production-path proof and coordinator rerun.
