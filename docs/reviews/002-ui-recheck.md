# UI review round 2: repair recheck (fresh independent critic)

Scope: frontend panel source at commit 6d838f7, contracts, gate docs, unit tests (rerun by me), Playwright spec plus screenshots (inspected, not rerun), reference crops (viewed directly as images).
This is not full native E2E and not overall shipping approval.
Native binary activation is blocked, so settings, Backpack and preview states in the real app are unverified and not approved here.
Tooling note: codebase-memory-mcp, context-mode and rtk-fronted shell conveniences beyond `rtk` itself are thin here, so inspection used native read plus `rtk`-fronted shell equivalents.
I ran `rtk proxy pnpm test` myself: 10 files, 141 tests, all green.
I did not rerun Playwright, cargo, or any server; the 4 Chromium E2E tests are per coordinator gate docs/verification/005-ui-repair-gate.md, which records a representative scope/escape/menu test first, then all 4 green.
No source edits, commits, or remote actions were made.
I own only this report plus `.local/review-ui-round2/**` artifacts; all reviewed source is read-only.

## Test-count discrepancy: explained, no coverage lost

The builder claimed 142 tests across 11 files; the coordinator observed and I confirm 141 tests across 10 files (`tests/ui/*.test.ts(x)` plus `tests/ui/e2e/panel.spec.ts` excluded from vitest).
The 10 files are App, commands, fixtureBackend, format, keyboard, previewUrl, query, regressions, results, scopeTokens.
The gap is a one-file, one-test miscount in the builder report, not a deleted regression file: every F1-F9 regression named in the repair list is present in `tests/ui/regressions.test.tsx`, `scopeTokens.test.ts`, `previewUrl.test.ts`, or `keyboard.test.ts`.
Do not treat the builder's 142/11 as verified; treat the executed 141/10 as the real count.

## Repair verdicts (harsh binary)

F1 folder/date scope wiring: FAIL (partial repair, one load-bearing gap remains).
F2 preview generation guard: ACCEPT.
F3 poll-driven re-search: ACCEPT.
F4 Tab trap: ACCEPT.
F5 menu dismissal: ACCEPT.
F6 partial error: ACCEPT.
F7 FAB persistence: ACCEPT.
F8 preview URL allowlist: ACCEPT.
F9 suggestion Escape: ACCEPT.

### F1 FAIL: unknown/ambiguous scope still searches the whole library

What is fixed: `setFilterToken` now writes canonical `in:`/`after:`/`before:` tokens (`src/lib/query.ts:352-367`), `resolveSearchRequest` threads `folderTerm` through `resolveFolderId` into `request.folderId` (`src/lib/query.ts:309-327`), the folder select writes resolvable ids (`src/components/ScopeBar.tsx:83`), and the fixture backend actually filters on `folderId`/`kind`/date/sort (`src/lib/fixtureBackend.ts:93-111`).
The selector path is pinned end to end: `tests/ui/regressions.test.tsx:243-276` asserts the request carries `folderId: 'f-pics'` and the field shows `bridge in:f-pics`.
The date path is pinned: `tests/ui/regressions.test.tsx:278-311` asserts `after:7d` round-trips into a `dateFrom` within tolerance.
What is not fixed: `runSearch` never stops on an unresolvable folder (`src/state/usePanel.ts:158-189` has no early return; it sets the error text and still calls `backend.search` with `folderId` unset).
The regression test at `tests/ui/regressions.test.tsx:340-367` is titled "does not silently search everything" but asserts the search IS still issued for every call with `folderId` undefined, alongside the error message.
The F6 test at `tests/ui/regressions.test.tsx:370-384` then locks in that behavior by requiring results to still render under an unresolvable-folder error.
An error banner next to full-library results is notification, not scoping: a user who types `in:Payroll` and sees results will reasonably believe they are Payroll results.
Smallest runnable fix: in `runSearch`, when the parsed query carries a `folderTerm` that resolves to no folder, skip `backend.search`, clear stale `response`/selection, keep the resolution error visible, and assert in the unknown-folder test that `search` was never called after the bad token (zero new calls, empty groups, error shown).
Keep the F6 non-blocking error row for genuine partial backend failures; an unresolved scope is a refusal, not a partial failure.

### F2 ACCEPT

`previewSeq` mirrors the search `requestSeq` on open, success, error, and close (`src/state/usePanel.ts:155,203-230`).
Both required regressions exist: newest-wins on out-of-order resolve (`tests/ui/regressions.test.tsx:47-79`) and no-reopen on close-then-resolve (`tests/ui/regressions.test.tsx:80-99`).
No new finding.

### F3 ACCEPT

`runSearch` now depends on `backend, folders, query, resultsPerGroup` only, with `folders` memoized on a content key (`src/state/usePanel.ts:135-150,189`), so index-poll array churn no longer mints new callback identities.
Both directions are tested: no extra search on progress-only ticks and re-search on a real limit change (`tests/ui/regressions.test.tsx:100-178`).
Nit, not a finding: the folderKey comment block at `src/state/usePanel.ts:137-143` is duplicated triplicate prose; harmless.

### F4 ACCEPT (code plus executed E2E, not just unit)

Grid-branch Tab handling is deleted: Tab now falls through to the browser in grid (`src/lib/keyboard.ts:79-97`), field Tab only completes a kind token (`src/lib/keyboard.ts:111`), cards use roving tabindex with one tab stop (`src/components/ResultCard.tsx:94`), and footer hints document the new binding (`src/lib/keyboard.ts:120-132`).
Unit pins plus the executed browser spec assert Tab leaves the grid (`tests/ui/e2e/panel.spec.ts:101-106`, green per `docs/verification/005-ui-repair-gate.md`).
I did not re-drive a live browser for focus; the coordinator's 4-green E2E plus the roving-tabindex source is the evidence cited, not an inference.

### F5 ACCEPT

Document-level outside-pointerdown and Escape dismissal plus menu state keyed to result id and selection (`src/components/ResultCard.tsx:36-71`); selection change therefore closes without an effect.
Unit covers outside click, Escape, and selection-move close (`tests/ui/regressions.test.tsx:212-236`); the executed browser spec asserts outside-click close (`tests/ui/e2e/panel.spec.ts:94-99`).
No new finding.

### F6 ACCEPT

Full alert only when nothing rendered (`src/components/ResultPanel.tsx:51-59`); otherwise a non-blocking `.panel-error` row above results (`src/components/ResultPanel.tsx:107-112`).
Both states are pinned (`tests/ui/regressions.test.tsx:370-404`).
Note: this correct component now also displays the F1 scope refusal non-blockingly, which is exactly why F1 must stop the search instead.

### F7 ACCEPT

FAB routes through `patchSettings({ backpackEnabled })`, optimistic with backend-refresh rollback on failure (`src/state/usePanel.ts:240-260`).
Pinned by `tests/ui/regressions.test.tsx:406-430`, including the failure-rollback path.
In-memory Backpack contents remain labelled as such; no persistence is implied.

### F8 ACCEPT (bounded Tauri read-only check done)

`vetPreviewUrl` allows `asset:`, `blob:`, explicit safe-raster `data:` images, and `http(s)` loopback only; it refuses `file:`, `javascript:`, remote hosts, SVG/HTML data types, and sniffable typeless data URLs with angle brackets (`src/lib/previewUrl.ts:31-62`, pinned in `tests/ui/previewUrl.test.ts`).
Tauri-side expectation is consistent as far as frontend-owned review can check: `src-tauri/tauri.conf.json:35` CSP permits `img-src data: asset: http://asset.localhost`, which is inside the frontend allowlist, and no broader remote image source is opened.
Consequence to keep in mind, not a defect: synthetic SVG thumbnails fall back to kind glyphs plus metadata rather than rendering SVG; that is honest and matches the hardening intent.

### F9 ACCEPT

First Escape with suggestions open records `dismissedQuery` and keeps the text; a second Escape clears; any query edit reopens because `suggestionsOpen` requires `dismissedQuery !== query` (`src/App.tsx:132-150,360-371`).
Pinned in the executed browser spec (`tests/ui/e2e/panel.spec.ts:84-91`, green per gate doc).
`/` uses select-all (`selectField`) while plain click/focus preserves text (`focusField`), which is the correct split (`src/App.tsx:156-167,335-337`).

## Reference fidelity: STILL FAIL (inspected directly, not inferred)

I viewed `docs/references/frontend/crop-panel.png` and `.local/e2e-results.png`, `.local/e2e-dark.png`, `.local/e2e-scopes.png` as images.
The reference is a borderless translucent blue glass pill (query only, no visible scope row) floating over the desktop, with a matching blue glass results sheet, one IMAGES group, and filename captions.
The build is an opaque light panel with 6 right-side pill controls, a persistent scope row (All/Photos/Videos/Audio/Documents plus Folder, Date, Sort selects), kind group labels, a count line, footer hints, and an always-visible Backpack shelf in the footer.
Dark mode is a coherent dark theme of the same chrome layout, not the reference material.
No pixel parity is claimed and no unseen states are invented; the material and chrome deltas above are visible at a glance.
Do not close the parity epic on this slice; translucency and chrome removal need a dedicated native-visual round against the real app window.

## What stays open (acknowledged, not new bugs)

Native panel hide, external drag/drop, remove-from-index, file image-query chooser, people search (correctly disabled), persistent Backpack contents, and the synthetic-fixture banner boundary all remain as labelled.
The banner stays on the browser branch only; nothing in this slice touches personal indexing.

## Smallest runnable fix list

1. F1 refusal: early-return in `runSearch` on unresolved `folderTerm` (no `backend.search`, clear stale response/selection, keep error); rewrite the unknown-folder regression to assert zero post-token search calls and empty groups.
2. Disambiguate builder wording everywhere "unknown scope shows an error" appears: showing plus searching is the bug, stopping is the requirement.
3. Optional tidy: collapse the triple-duplicated folderKey comment in `usePanel.ts:137-143` to one paragraph.
4. Nothing else in F2-F9 needs a fix pass; hold the reference-fidelity pass for the native-visual round where `crop-panel.png` exactness can actually be verified.
