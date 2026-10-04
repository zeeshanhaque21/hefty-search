# Watcher privacy, restart and revocation critique

Fresh independent-context Space Bunny critic returned FAIL for the d3d8689 watcher slice, not the whole app.
Its report write was denied by the harness, so the coordinator preserved this evidence summary.
The watcher merge is blocked pending repair and fresh re-review.
Tracking: issue #14 on continuation PR #1.

## Reviewer-executed failures

The reviewer ran the real OS-edit representative successfully before its full suite.
Its full watcher run returned fourteen passed and three failed under a symlinked temporary-root spelling.
The private-directory and internal-write tests each found three private records instead of zero.
The reopen test stopped before its real-edit assertion because persisted canonical paths differed from raw fixture paths.
Reviewer format and clippy passed.

The coordinator's prior seventeen-pass run remains an actual passing run under its explicit, non-aliased project temporary directory.
It does not cover the reviewer's alternate topology and does not invalidate the new failures.
The reviewer's accusation of false counts or a misread original falsifier is not established across these different environments.
The correct conclusion is insufficient topology coverage, not fabricated execution.

## Coordinator differential reproduction, before repair

The coordinator created project-local tmp-real and a tmp-link symlink pointing to it under .local/watcher-repair/.
The production private_directory_bytes_are_never_indexed_under_an_ancestor_selection case passed with tmp-real and failed with tmp-link, finding three private records.
The production a_reopened_store_resumes_persisted_roots_and_publishes_a_real_edit case passed with tmp-real and failed with tmp-link at the persisted-path assertion.
Both test arms used identical current source and selected synthetic fixtures, with only TMPDIR/TMP/TEMP spelling changed.
This is actual production-path failure evidence, not the reviewer's copied-predicate proof binary.

## Root cause confirmed by the differential

Private roots retain raw constructor spellings, while the walker operates on a canonical root.
Exact path equality misses exclusions when an ancestor is a symlink alias.
The notify predicate shares the same raw private roots and needs consistent path identity too.
The reopen test must compare canonical folder identity while still exercising the subsequent real OS edit.
The repair must preserve first-run creation of missing index/model directories; canonicalizing nonexistent paths before creation is not a valid general fix.

## Additional source-inspected hypotheses requiring regression proof

The walker silently discards traversal errors, then reconciles its partial file list as missing records.
Post-cancellation cleanup deletes records without republishing, potentially allowing another publisher's interim snapshot to leave stale installed results.
A full queue can be occupied by root A while dropping root B's only event; the comment claiming every dropped event is a duplicate is unsupported.
These are actionable code-inspection findings, but the reviewer did not dynamically reproduce those three scenarios.
The builder must add production-path failing regressions before claiming each defect fixed.

The scan_progress hook is distinct from the panel's progress object, contrary to the original observability justification.
Cancellation and an incomplete IndexOptions comment also need truthful wording, not behavior changes justified only by comments.

## Preserved positives and limits

Real OS events, no blanket basename exclusion, encrypted fixture-byte checks, production unwatch/removal routing, and uncapped burst convergence have executed evidence.
The single-publisher in-flight removal case passes but does not cover the concurrent-publisher hypothesis.
The former infinite-feedback-loop claim remains retracted; extra rescans were self-limiting.
No native GUI, Windows runtime, cross-process app restart, throughput, ASR cost or whole-app acceptance is offered.
