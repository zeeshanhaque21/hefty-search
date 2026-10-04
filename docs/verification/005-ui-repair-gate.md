# UI repair round development gate

Date: 2026-10-04.

## Coordinator-executed checks

`rtk proxy python3 scripts/verification/run_gate.py --phase frontend --timeout 300`

Typecheck, lint, unit/component tests, and web build all returned exit code zero.
The executed test summary reported 141 tests across ten files, not the builder's reported 142 tests across eleven files.
The coordinator records the actual observed count without inferring why those totals differ.
Exact commands, durations, exit codes, and local log paths are in gate-20261004T094732Z.json.

Representative browser check: `rtk proxy pnpm test:e2e --grep 'scope, escape layering'`.
Result: one Chromium test passed before the full browser suite was run.

Full browser suite: `rtk proxy pnpm test:e2e`.
Result: four Chromium tests passed, including scope/escape/menu regression interactions.
These tests use the explicitly synthetic browser backend and do not demonstrate native file indexing or semantic retrieval.

## Builder-reported repairs

The builder reports fixes for all nine findings in docs/reviews/001-ui-review.md.
The changes cover canonical scope tokens and selected-folder resolution, preview response generations, polling dependencies, keyboard focus, menu dismissal, partial-result errors, Backpack setting persistence, preview URL validation, and suggestion dismissal.
It also reports failing-first regression tests and an incidental focus-selection fix.
Fresh independent source and interaction review is still required before accepting those repairs.

## Still open

Reference fidelity remains failed and was not addressed in this repair slice.
Native hide, external drag/drop, remove-from-index, file image-query selection, people search, and persistent Backpack contents remain incomplete.
The latest completed repair snapshot requires its own remote CI result; an older WIP CI failure is not the final result for this working tree.
No native macOS, real semantic, or Windows runtime pass is claimed.
