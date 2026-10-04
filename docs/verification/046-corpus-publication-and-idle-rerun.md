# Corpus publication and idle refresh checkpoint

Date: 2026-10-04.

The backend representative initially observed revision 2 to 2 because the actual background scan wrote sealed records without rebuilding the in-memory SearchIndex.
The completed backend slice now publishes the rebuilt corpus when background scanning finishes, with the index and revision installed under the same write lock.
The wire generation starts at one after a successful open and increments per successful publication.
It is process-lifetime state and can reset after restart.
An idempotent unknown-folder removal can still publish an identical index and increment the generation; the signal is not a content-change hash.

The builder reports 163 library, twenty-four indexing, eight action, and six namespace tests passing for this slice.
Its clippy attempt failed on the active protocol owner's redundant closure; that failure was handed to its owner, not suppressed or called green.
The coordinator has not yet rerun the entire updated backend gate while protocol ownership remains active.

## Coordinator wire join

The coordinator added get_state to the real production-wrapper probe and ran published_corpus_revision_crosses_the_production_state_wrapper exactly.
Result: exit zero, one test passed with zero filtered cases.
The real state wrapper returns initial revision one, a higher revision after actual selected-file indexing, the same revision on repeated polls, and the same revision after a settings-only patch.
The selected lexical source remains byte-identical.
This is real wrapper/index-state serialization under MockRuntime, not rendered native indexing or a watcher.

## Fully idle UI receiver

The coordinator first ran the exact rendered-App representative observes a republication while nothing at all is moving.
Result: exit zero, one case passed; twenty nonselected cases were filtered by Vitest's targeted-run mechanism.
It then ran typecheck, lint, the full unit suite, browser E2E, and build.
All returned exit zero: fifteen unit files, 228 passing tests plus one capture-generation skip, twelve browser cases, and a successful web build.
Unit stderr was empty; Playwright stderr contained only the known NO_COLOR/FORCE_COLOR warning.

The same existing 1200-millisecond interval now runs while the panel is mounted, including fully idle state.
Stable revisions poll state without rerunning search; StrictMode admission, unmount cleanup, legacy fallback, invalid integer rejection, revoked-scope refusal, and stale response rejection are covered.
The representative uses controlled backend publications and real App/DOM, not an automatic native filesystem event.

## Readiness and remaining acceptance

The inference builder has removed disk verification from unloaded status while retaining strict pinned verification on explicit load and preparation.
Its earlier handoff reports 69 ordinary tests, but the coordinator's subsequent named-target rerun corrects that inflated target-count mapping in docs/verification/047-coordinator-cheap-readiness.md.
The coordinator found the opt-in real-cache test checked the manifest's expected bytes rather than actual fixture presence and assigned a narrow prerequisite repair.
That correction is not a reason to reintroduce hashing in status or claim metadata establishes integrity.

Actual corpus state serialization, fully idle UI polling, and cheap native readiness are separate boundaries until the final joined checks run.
The current tests do not establish ordering of two overlapping publications built from different store snapshots; that concurrency property still needs a falsifiable runtime check and independent review.
The shared write lock proves installation ordering, not by itself that an older prebuilt snapshot can never replace a newer one.
Production dispatch admission remains in its own active lane.
Fresh Muse acceptance, unlocked native rendering, continuous native playback, Windows execution, automatic watchers, and full-app completion remain open.
