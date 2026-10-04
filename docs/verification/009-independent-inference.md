# Independent inference-core acceptance

Date: 2026-10-04.

Fresh Muse review in docs/reviews/003-inference-review.md gives PASS for the inference core.
This is independent executed evidence, not a repetition of builder claims.

## Executed by the reviewer

- Twenty unit tests and nine preprocessing tests passed.
- Clippy passed with warnings denied across all targets.
- Seven real-model tests passed in a single 1059-second run.
- An independent audit harness exercised the neutral-filename NASA photo and geometric distractors.
- All six manifest digests were checked against upstream model artifacts.

The NASA photo ranked first for the descriptive planet query, with cosine 0.1307 versus roughly -0.04 and -0.07 for geometric distractors.
The observed visual/document dimensions were 1152/768 with unit L2 norms.
On-topic document queries outranked the off-topic query, and the lexical filename baseline did not supply the photo answer.
Negative inputs returned typed errors rather than fake vectors.
The reviewer used a small owned tokenizer copy for corruption coverage and did not mutate the real model cache.
The timings are single-run observations, not performance benchmarks.

## Remaining hardening

The reviewer found a stale bicubic-only preprocessing comment and missing code-level host/redirect validation in download_one.
Pinned SHA-256 checks still enforce downloaded-byte integrity, but the approved contract also requires allowlisted HTTPS endpoints and verified redirects.
The original Space Bunny inference builder is now fixing that network policy with bounded tests and a small real download, without repeating the full 5 GB suite.
status.ready denotes loaded sessions; cache files are reverified on load, not rehashed on each UI poll.

## Boundaries

This does not demonstrate native index-to-query fusion, desktop IPC, application responsiveness, or visual parity.
Offline behavior was established by source-path inspection, not a live network-denied test.
The backend bridge must still prove finite query embeddings and actual current-model vector scoring before reporting semanticReady.
