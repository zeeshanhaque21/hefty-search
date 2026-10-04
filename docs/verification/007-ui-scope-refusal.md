# Unresolved folder-scope refusal

Date: 2026-10-04.

## Coordinator-executed development gate

`rtk proxy python3 scripts/verification/run_gate.py --phase frontend --timeout 300`

Typecheck, lint, 151 unit/component tests across ten files, and web build all passed.
Exact commands, exit codes, durations, and local log paths are in gate-20261004T100858Z.json.

## Fresh independent result

Muse accepted F1 in docs/reviews/004-ui-scope-refusal.md.
It independently ran all 151 unit/component tests and the representative scope/escape/menu browser E2E test successfully.
It verified early refusal before the only backend.search call, clearing prior results and selection, retaining the folder-resolution error, and rejecting stale responses or errors from prior searches.
Unknown and ambiguous scopes are both covered by zero-call assertions.
Valid scopes recover search, and genuine partial-result warnings have separate coverage.
The previous independent recheck accepted F2-F9, so all nine original UI correctness findings now have independent acceptance.

## Still not accepted

Visual fidelity remains failed.
Native IPC, desktop indexing/search, unavailable feature controls, real-model fusion, and Windows runtime validation are not established by these frontend tests.
The earlier passing remote CI run predates this F1 fix; the new snapshot requires its own CI result.
