# F1 folder-scope refusal recheck (fresh independent critic)

Scope: narrow F1 only. Frontend source read-only at leased worktree, branch feat/desktop-search. F2-F9 not reopened. No source edits, commits, or remote actions. Owned paths only: this report plus `.local/review-ui-scope/**`.

## Verdict

F1 folder/date scope refusal: ACCEPT.

Whole frontend fidelity remains FAIL / native unverified (prior finding stands, not re-litigated here): public reference crop `docs/references/frontend/crop-panel.png` vs `.local/e2e-results.png` differ in material and chrome. No reference binary access. Scope acceptance is not app completion. Native hide/drag/remove/image picker/people/Backpack persist still open per coordinator.

## What was checked

- `src/state/usePanel.ts:151-198` (`runSearch`): generation bumped first (`requestSeq.current`, lines 155-156) before any refusal, `commandMode` early return (158-162), `resolveSearchRequest` (163-166), refusal on any error (171-178): sets scope error, clears `response`/`selectedId`, sets `searching=false`, returns without `backend.search`. Only `backend.search` call site is line 183, behind the refusal. Stale guards at 184/191/196 enforce newest-wins for both resolve and reject.
- `src/lib/query.ts:273-302` (`resolveFolderId`): exact id, exact path/suffix, basename; ambiguous path (292) and ambiguous basename (298) refused with "matches more than one indexed folder"; unknown (301) refused with "No indexed folder matches"; empty (278) and zero-folders (280) refused. `resolveSearchRequest` (309-327) never sets `folderId` on refusal, appends error.
- Error surfacing, two paths, both actionable: `src/App.tsx:138-147` derives `folderError` from current query/folders, `src/components/ScopeBar.tsx:82,129-133` flags `aria-invalid` and renders scopes-error alert; `searchError` from refusal renders via `src/components/ResultPanel.tsx:51-59` (full alert when nothing rendered) and `:107-112` (non-blocking row when results exist). Refusal clears groups so the full-alert branch is the one hit.
- Bypass sweep: `backend.search` has one call site (`usePanel.ts:183`). `/search` and `/clear` route through `host.runSearch()` (`src/lib/commands.ts:66-84`), so typed `in:` tokens in slash-set queries hit the same refusal. `commandMode` lines return before search. `imageSearch` (`src/App.tsx:416-428`, `src/lib/fixtureBackend.ts:233-235`) takes no query or folder scope; it is a capture flow, not a typed-query bypass. No `folderTerm:`/`dateFrom:` writer drift: `setFilterToken` writes canonical `in:`/`after:`/`before:` (`query.ts:352-367`).
- Known-good paths unchanged: no-token search still sends no `folderId` (regression 483-501); id/basename/path resolution still searches (503-540); date round-trip intact.
- F6 independence: genuine partial-warning test uses query `partial` with no folder token and asserts results plus visible "lexical only" warning (`tests/ui/regressions.test.tsx:548-577`). No test asserts results under a scope error anymore; the prior bug-locking test is gone.

## Tests executed by me

- `rtk proxy pnpm test` (full unit/component): 10 files, 151 passed. Log excerpt saved at `.local/review-ui-scope/unit.log`.
- `rtk proxy pnpm test:e2e --grep 'scope, escape layering'`: 1 passed (Chromium, 1.6s test, 3.2s total). Controlled dev server on 1420, no process killed. Log saved at `.local/review-ui-scope/e2e-scope.log`.
- Delivered E2E assertions inspected, not assumed (`tests/ui/e2e/panel.spec.ts:76-89`): invalid `in:NoSuchFolder` asserts error text visible, folder `aria-invalid=true`, Photos listbox hidden, count line hidden; recovery `fill('bridge')` asserts Photos visible again and `aria-invalid` removed. Absence alone is not the proof; the unit spy tests pin zero `backend.search` calls for unknown (326-347), ambiguous (349-369), stale-clear (371-399), in-flight resolve discard (401-430), stale reject preserves scope error (432-459), and recovery re-searches with correct `folderId` (461-481).

## Residual defects

None load-bearing for F1. No fix requested.

Notes, not findings:
- `imageSearch` ignores folder scope by design (capture flow). If product intent is folder-scoped visual search, that needs a spec, not a bug fix here.
- `renameFile` calls `runSearch` (`usePanel.ts:355`); under a bad scope it will correctly refuse rather than refresh. Correct behavior.
