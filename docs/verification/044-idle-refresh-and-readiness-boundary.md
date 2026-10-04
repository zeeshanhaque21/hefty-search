# Idle refresh and readiness boundary

Date: 2026-10-04.

The frontend revision receiver passed builder execution with 224 unit tests, one capture skip, twelve browser tests, typecheck, lint, and build.
Its representative held model downloading true to keep the existing busy polling interval alive while indexing status remained terminal.
That proves revision-driven refresh when polls occur, not observation of publications after the panel becomes fully idle.
The builder explicitly disclosed that fully idle state still stops polling, and the coordinator has not accepted that receiver-only slice as complete freshness behavior.

## Granted idle lifecycle repair

The UI owner now has a narrow grant to keep the existing polling effect active while the panel is mounted, using its existing cadence and cleanup rather than introducing a second timer or service.
New tests must hold both indexing and models fully idle and prove a changed publication refreshes the current query once.
Stable revisions must not cause repeated searches, and unknown scopes must still clear results without issuing search calls.
Watcher implementation and automatic disk-change detection remain outside this grant.

## Readiness cost prerequisite

Coordinator source inspection confirms EngineInner.status returns quickly for loaded sessions but calls verify_all over the model root whenever sessions are not loaded.
InferenceBridge.status calls it from AppState state polling.
Thus the loaded-state poll is cheap, while an unloaded complete cache is still rehashed on each state request.
This contradicts the existing no-full-cache-hash-on-progress-poll contract; the earlier digest optimization does not eliminate that caller problem.

A disjoint inference owner now has a narrow grant to make status report only loaded-session readiness and download state with actionable unloaded messaging.
It must not replace full verification with a size or mtime shortcut and claim files verified.
Explicit load and model preparation still verify every pinned byte and return missing/corrupt-model errors.
No additional full-cache benchmark or session load is authorized by this readiness repair.

The UI tests can run against controlled backend state while the cheap-readiness dependency is repaired separately.
Real native polling acceptance requires both completed slices and the backend publication field, not merely an idle UI timer.
Current artifacts belong in .local/corpus-revision/frontend/idle-handoff.json and .local/readiness-poll/handoff.json.
Required Muse review, locked desktop inspection, Windows runtime, and full-app completion remain open.
