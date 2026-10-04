# UI review round 1: frontend panel slice (fresh independent critic)

Scope: frontend panel source, contracts and acceptance docs, unit tests (rerun by me), Playwright spec and screenshots (inspected, not rerun), reference crops (viewed natively).
This is not full native E2E and not overall shipping approval.
Native binary activation is blocked, so settings, Backpack and preview states in the real app are unverified and not approved here.

Tooling note: codebase-memory-mcp, context-mode and rtk are not available in this runtime, so inspection used native read and shell equivalents.
I ran `pnpm test` myself: 7 files, 93 tests, all green.
I did not rerun Playwright E2E, cargo, or any server; the 3 Playwright tests are per builder report plus the 6 screenshots I inspected.
No source edits, commits, or remote actions were made.

## Verdict: FAIL for this slice

The implemented interactions are largely correct and honestly labelled, but one high-severity correctness bug (folder scope never constrains search, date scope controls write tokens the parser ignores) plus reference fidelity failing exactness means this slice does not pass.
The biggest remaining gap is reference fidelity: the build renders an opaque light panel with persistent scope chrome, while the reference is a borderless translucent blue glass pill and sheet floating over the desktop.
The biggest correctness bug is the scope wiring described in F1 below.

## Reference fidelity: FAIL (not exact)

Compared `.local/e2e-results.png` and `.local/e2e-dark.png` against `docs/references/frontend/crop-panel.png`, `crop-panel-2x.png`, `contact-sheet.png`, and `hero-search-ready.webp` at matched scale with labels discounted.
Semantic fixture photos differ by design, so that part is excluded; chrome and material are judged.
The reference pill is borderless translucent blue glass with white text, 3 right-side icons, and no visible scope row.
The build pill is a light solid bar with 6 right-side controls and a persistent scope row beneath it (All, Photos, Videos, Audio, Documents plus Folder, Date, Sort selects).
The reference results sheet is translucent blue glass with one IMAGES group, filename captions, and a detached circular Backpack button.
The build sheet is near-opaque white or gray with kind group labels, count line, count badges, footer hints, and an always-visible Backpack shelf in the footer.
Dark mode is a coherent dark glass theme but it is still the same chrome layout, not the reference look.
Empty states match in wording ("No Assets Found") but not in material or surrounding chrome.
No pixel measurements are claimed because the native binary is blocked; the material and chrome differences above are visible without measuring.
Do not close the parity epic on this; the panel needs a native-translucency pass against the real app before any fidelity signoff.

## What is correctly implemented (checked, not assumed)

Stale search races are guarded: `src/state/usePanel.ts:137-171` uses a `requestSeq` counter and drops late responses for both success and error paths, and selection is preserved when still present.
Kind, sort, date, and limit tokens parse, round-trip, and reach the backend: `src/lib/query.ts:254-264` maps them into `SearchRequest`, and `tests/ui/query.test.ts:112-136` pins the contract.
Error rendering is honest: boot failure banner (`src/App.tsx:423-427`), search failure alert (`src/components/ResultPanel.tsx:51-59`), preview failure alert (`src/components/PreviewPane.tsx:44-52`), and the synthetic banner is always present on the fixture adapter (`src/App.tsx:417-421`).
Fixture isolation is clean: `src/lib/backendRuntime.ts:12-22` selects the real adapter only under Tauri, thumbnails are inline synthetic SVG (`src/lib/fixtures.ts:30-51`), and nothing hits the network for preview.
Drag safety holds: `src/components/ResultCard.tsx:45-50` exposes only an indexed id plus display name, never a source path, and `src/components/BackpackShelf.tsx:42-59` refuses desktop file drops out loud.
Thumbnail fallback is honest: `src/components/Thumb.tsx:24-52` shows a kind glyph while loading or on failure, never a broken image.
Theme and reduced motion are wired: `src/lib/theme.ts:11-32`, applied in `src/state/usePanel.ts:108-118`, with CSS kill switches in `src/styles.css:61-73`; dark and light screenshots both render coherently.
Polling is gated on busy state: `src/state/usePanel.ts:124-130` polls only while indexing or models are active.
People search ships disabled with an explicit unavailable note (`src/state/usePanel.ts:41`, `src/components/SettingsPanel.tsx:160-177`), which matches the acceptance rule against implying it works.
Known incomplete features are correctly classified as incomplete, not bugs: native panel hide, external drag and drop, file image chooser (`imageSearch` always uses `screenCapture: true`, `src/App.tsx:374-386`), remove-from-index (explicit not-built notice, `src/state/usePanel.ts:309-311`), people search disabled, Backpack in-memory only.

## New findings (ranked)

F1, high, folder scope never constrains search and date scope controls write dead tokens.
`ScopeBar` writes `setFilterToken(query, 'folderTerm', ...)` (`src/components/ScopeBar.tsx:80`), `setFilterToken(query, 'dateFrom' | 'dateTo', ...)` (`src/components/ScopeBar.tsx:45-46`), which emit `folderTerm:`, `dateFrom:`, `dateTo:` tokens.
The parser only accepts `in:`/`folder:`, `after:`/`since:`, `before:`/`until:` (`src/lib/query.ts:203-226`), so those written tokens fall into the default branch and become free search text.
Separately, `toSearchRequest` drops `filters.folderTerm` entirely (`src/lib/query.ts:254-264`), and `usePanel` never supplies `options.folderId`, so even a correctly typed `in:X` token never reaches the backend.
The folder select therefore cannot reflect its own choice (it reads the `in:`/`folder:` aliases it never writes), the date select snaps back to index 0, and `ActiveFilterChips` never shows them.
Unit tests pin only the `kind` slot round-trip (`tests/ui/query.test.ts:90-110`), which is why this passed green.
Regression: `setFilterToken('bridge', 'folderTerm', 'Photos')` must produce a string `parseQuery` maps back to `filters.folderTerm`, `setFilterToken(x, 'dateFrom', '7d')` likewise, and `toSearchRequest(parseQuery('bridge in:X'))` must carry a folder constraint the fixture backend actually filters on.
Smallest repair: make `setFilterToken` write the canonical alias the parser accepts (`in:`, `after:`, `before:`), thread the folder term through `toSearchRequest`, and add round-trip tests for every slot.

F2, medium-high, preview has no generation guard, so fast stepping or close-during-load can show the wrong file.
`openPreview` (`src/state/usePanel.ts:191-206`) awaits `backend.getPreview` with no sequence counter, unlike `runSearch`.
Two rapid `stepPreview` calls (`src/App.tsx:155-165`) can resolve out of order and leave the earlier file displayed, and closing the preview while a fetch is in flight still applies the late payload after close.
Regression: stub `getPreview` with deferred promises, open A then B, resolve B then A, and assert B stays displayed; also close-then-resolve and assert the pane stays closed.
Smallest repair: mirror the `requestSeq` pattern for preview with a `previewSeq` ref checked before every state write.

F3, medium, search re-fires on unrelated state updates while indexing.
`runSearch` closes over all of `appState` (`src/state/usePanel.ts:137-171`, deps `[appState, backend, query]`) and the debounce effect depends on `runSearch` (`src/state/usePanel.ts:175-183`).
Every 1200 ms poll refresh during indexing produces a new `runSearch` identity and re-issues search, causing spinner flicker and backend load for no query change.
Regression: render with a controllable backend, change only `indexing.processed`, and assert `search` call count does not grow.
Smallest repair: depend only on `appState?.settings.resultsPerGroup` (plus backend and query) instead of all of `appState`.

F4, medium, keyboard Tab is trapped in the result grid.
`resolveKey` maps Tab to row moves whenever focus is `grid` (`src/lib/keyboard.ts:82`), and cards use `tabIndex={-1}` (`src/components/ResultCard.tsx:60`), so keyboard users can never Tab past the grid to the footer, Backpack, or sheets.
Regression: focus grid, press Tab, assert focus leaves the grid or the action is at least Escape-recoverable; currently it moves selection instead.
Smallest repair: reserve Tab for focus movement in grid (or Shift+Tab out) and move row jumps to another binding, documenting the change in the footer hints.

F5, low-medium, the card context menu never dismisses on outside click, Escape, or selection change.
`ResultCard` opens on right-click (`src/components/ResultCard.tsx:68-71`) and closes only via its own toggle or item click; there is no document listener and Escape inside the card is unreachable because focus sits on the card button.
Regression: open the menu, click elsewhere, assert it closes.
Smallest repair: close on outside pointerdown, on Escape, and whenever `selected` or the result id changes.

F6, low, search errors are invisible when any group renders.
`ResultPanel` shows the error block only when `groups.length === 0` (`src/components/ResultPanel.tsx:51`), so a partial failure with stale groups shows a normal count and swallows the message.
Smallest repair: render a non-blocking error row above results whenever `error` is set, keeping the full alert for the empty case.

F7, low, the Backpack FAB toggle is local-only while the settings switch persists.
`toggleBackpackVisible` mutates `appState` in place (`src/state/usePanel.ts:216-224`) without calling `patchSettings`, so a refresh from the backend discards it; the settings Backpack switch and `commandHost.setBackpackVisible` do persist.
Smallest repair: route the FAB through `patchSettings({ backpackEnabled })` with the same optimistic pattern.

F8, low, preview media URLs are passed to media elements unvalidated.
`PreviewPane` renders `preview.localUrl` into `img`/`video`/`audio` src (`src/components/PreviewPane.tsx:56-64`) with no scheme check.
The current backends are trusted and local-only, so this is hardening rather than an active hole.
Smallest repair: allowlist `asset:`, `data:`, `blob:`, and `http(s)` loopback before rendering, and show the metadata-only fallback otherwise.

F9, low, Escape with suggestions wipes the whole command line.
`dismiss` maps Escape to `setQuery('')` when suggestions are open (`src/App.tsx:327-330`), destroying a half-typed `/theme da` instead of just closing the list.
Smallest repair: dismiss the list first (track a dismissed flag or blur the suggestion state) and require a second Escape to clear.

## Concrete repair list for the builder (in order)

1. Fix F1 scope token wiring and add slot round-trip plus end-to-end filter tests for kind, folder, date, sort, and limit.
2. Add the preview generation guard (F2) with the two stated regression tests.
3. Narrow the search effect dependencies to stop poll-driven re-search (F3).
4. Free Tab from grid navigation or document the trap fix with updated footer hints (F4).
5. Add outside-click and Escape dismissal to the card menu (F5).
6. Show non-blocking search errors above partial results (F6).
7. Persist the FAB Backpack toggle (F7) and keep the in-memory Backpack limitation labelled.
8. Allowlist preview URL schemes (F8).
9. Soften Escape-with-suggestions to close the list before clearing (F9).
10. Do not attempt the translucency and chrome parity pass in this slice; that belongs to a dedicated native-visual round against the real app window, where `crop-panel.png` exactness can actually be verified.
