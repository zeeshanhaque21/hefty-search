# Task list: ECC full orchestration continuation (Gate 1)

Canonical document location: the primary repository checkout at /Users/zeeshanhaque/Projects/tools/hefty-search/docs/orchestration/066-ecc-task-list.md.
Any leased-worktree copy is a branch-publication mirror, not the user's review location.

## Status of this document

Planning artifact only.
The delegated planning phase ran no implementation, test, build, GUI, git mutation or review command.
Coordinator read-only intake and inspection are separate from planner execution.
Builder-reported counts below are imported evidence, not accepted results.
No-mistakes is uninitialized; nothing here is a no-mistakes pass.

## Size tier

`large`.
Cross-cutting, new external capabilities, multiple open questions, security triggers on nearly every slice.
Phases 1, 2, then 4, 5, 6 per slice, with Gate 1 now and Gate 2 before each commit.

## Source seams reused, not recreated

Reuse watcher selection/authorization in src-tauri/src/watcher.rs and bounded scanning in src-tauri/src/indexer.rs.
Reuse authorized preview, rename, reveal, image search and model preparation in src-tauri/src/commands.rs.
Reuse opaque media URLs, range parsing and bounded dispatch in src-tauri/src/media.rs.
Reuse sealing and FixedKeyProvider in src-tauri/src/crypto.rs, and encrypted occurrences/reconciliation in src-tauri/src/store.rs.
Reuse retrieval planning in src-tauri/src/inference_bridge.rs and OCR in src-tauri/src/extract/ocr.rs.
Reuse lifecycle helpers in src-tauri/src/window.rs; confirm the reported uncalled Escape seam before changing it.
Use people_supported and people_enabled in src-tauri/src/model.rs as the truthful opt-in capability gate.
Read each stable local version after handoff because indexed line offsets predate the imported WIP.
Baseline `PR #9` at `896dc9d` stays merged and reused; no re-scaffold.

## Stage A: import and stabilize the three prior WIP slices

No WIP merges before Gate 2, even though earlier push authorization exists.

### T-A0 research-check, external tooling and digests (owner: delegated research role, path1)

Operation: research-only, `orch-add-feature` pre-step.
Check installed `cargo-llvm-cov`, `cargo-tarpaulin`, `ffmpeg`/`ffprobe` presence, the pinned model digest manifest, and `hefty-inference` provider API before any new dependency.
Use installed source and Context7/vendor documentation for API questions, and package/repository research only when an unmet capability needs a dependency.
Output: recorded availability table in `docs/verification/`.
Blocking: coverage instrumentation and media tool bundling cannot start until this exists.

### T-A1 watcher topology and privacy repair, import (owner: path1, `orch-fix-defect`, issue #14, PR #1)

Deps: none beyond baseline.
Paths owned: `src-tauri/src/watcher.rs`, `indexer.rs`, `state.rs`, `commands.rs`, `src-tauri/tests/backend_watcher.rs`.
Red: the four builder falsifiers must be reproduced as failing tests from coordinator run, under both project-local `tmp-real` and `tmp-link` alias topologies, not from builder narration.
Green: 26 watcher cases pass under both topologies plus the reported 165/25/6/8 library, indexing, namespace, action counts, re-run by coordinator.
Evidence levels: production backend integration means a real OS disk edit reaches search after encrypted-store reopen under both topologies.
Whole-app acceptance additionally requires a separate-process native restart and UI search; backend integration alone is not whole-app proof.
New obligation: `publish_store_corpus` is now public; the review must judge whether that widened surface is justified or should narrow to `pub(crate)`.
Acceptance pinned: private bytes never indexed under alias ancestors, absent model root excluded without creation, unreadable subtree never reconciled as deletions, revoked-root purge cannot be lost to a stale snapshot, one root's burst cannot swallow another root's only event.
Out of scope: coarse root rescan throughput, Windows runtime.

### T-A2 encrypted persistent Backpack, checkpoint intake (owner: path2 lease only, `orch-add-feature`, issue #10, PR #11)

Deps: T-A0 for coverage tooling; path2 builder has handed off stable, uncommitted WIP and stopped at Gate 1.
Imported builder results: ten backend Backpack cases, seven production-transport cases and twenty-five frontend Backpack cases, plus typecheck, lint and web build.
The reported 245 backend passes aggregate separate reruns after an initially failing sweep, not a single clean full-suite run.
After approval, independently re-run a representative and then the full stabilized sweep, format/clippy, all affected transport suites and frontend gates before code/security reviews.
Paths owned: `src-tauri/src/store.rs`, `crypto.rs` usage, `commands.rs` Backpack surface, `src/components` Backpack UI, planned `src-tauri/tests/backend_backpack.rs`.
Red/green: reconstruct failing persistence and failed-write regressions against the baseline, then verify the actual selected-fixture index/search/add/store-reopen/list/remove flow through repaired production commands.
Frontend restore and add/remove races must resolve correctly; failed writes must remain visible rather than falsely reported successful.
Evidence levels: encrypted on-disk inspection and FixedKeyProvider-backed production commands are backend integration, not whole-app proof.
Native persistence across a separate process and OS-keychain readback is a distinct T-C1 gate.
Security review mandatory: cryptography, secrets, file paths, user input.
Acceptance pinned: no arbitrary-path actions from a restored record, backend-authorized ids only, source checksums unchanged across add/reopen/remove.
Native restored-shelf appearance and user flow remain unverified; jsdom and MockRuntime evidence cannot close that gate.

### T-A3 native launch, reopen, shortcut fallback, intake (owner: path3 lease, `orch-fix-defect`, issue #12, PR #13)

Deps: T-A0.
Paths owned: src-tauri/src/lib.rs, window.rs, state.rs/model.rs polled state, src/App.tsx and related panel tests, existing src-tauri/tests/native_launch.rs.
Red: Escape-hide must be reproduced as an actual failing behavior test first, because `handle_window_event` has no caller and no frontend hide path; a compilation error from a missing seam is not a behavior red.
Green: picker-selected project-local root drives a real visible panel, real indexing, real search; hidden-to-visible reopen and focus proven on the real app.
Whole-app vs core: the whole-app gate is a real 720x460 native capture with visible panel plus a real reopen, not `MockRuntime.is_visible` which is vacuously true.
Security review mandatory: shortcut ownership, keychain access, window events.
Acceptance pinned: shortcut-conflict fallback is observable, persisted in the polled status and user-actionable; shortcut rebinding must remain safe and truthful.
The artifact remains unsigned and labeled unsigned.
Deferred: signing, reference pixel parity, Windows runtime.

## Stage B: representative selected-fixture deliverable

Highest-value gate for a search app; sequenced before broadening.

### T-B1 native picker-to-semantic-photo lane (owner: path1 after T-A1, `orch-add-feature`)

Deps: T-A1, T-A3.
First measure the existing app against the representative query describing visible content absent from filename and extracted text.
If the flow is missing or fails, capture that behavior as a red regression before repair; do not manufacture a failure when existing behavior passes.
Green: real hit with recorded loaded model identity, applied retrieval lane, and candidate scores from `plan_query`.
Whole-app vs core: whole-app is native panel plus real model; core is `image_search_impl` over a store fixture.
Acceptance pinned: `semanticReady` alone is explicitly not acceptance.

### T-B2 OCR-content and document/invoice lanes (owner: path1, `orch-add-feature`)

Deps: T-B1.
First check the native neutral-filename screenshot-like fixture and text PDF/invoice against their unique phrases, then reproduce any missing/failing behavior as a red regression.
Green: OCR hit and document hit on the same real app, lane identity recorded per query.
Acceptance pinned: expected source ids and phrases recorded before indexing.

### T-B3 fixture integrity and malformed handling (owner: path1, `orch-fix-defect`)

Deps: T-B2.
Test empty/malformed fixtures and interrupted jobs against the actual baseline, and reproduce any silent-success defect before changing it.
Green: failures visible, recoverable, tracked separately from processed counts.
Resolve the documented native code/retryable error-envelope gap compatibly, retaining kind/action consumers and testing production serialization.

## Stage C: whole-app reliability, actions, and distribution gates

### T-C1 isolated keychain restart and encrypted-record round trip (owner: path1, `orch-fix-defect`)

Deps: T-A2.
Check library, settings and encrypted records through a real process restart, and reproduce any observed loss before repair.
Green: all three survive a real separate-process run against the OS keychain, not only `FixedKeyProvider`.
Security review mandatory.

### T-C2 whole-app offline and network-denial (owner: path1, `orch-fix-defect`)

Deps: T-B3.
Run a successful live network control and its denied counterpart before the selected native search/indexing sample under OS-level network denial.
Treat a component that cannot complete offline as a reproduced failure; do not infer attempted traffic solely from successful execution in a denial sandbox.
Green: whole-app OS-level network denial passes; existing core cached-inference proof is not a whole-app verdict.
Acceptance pinned: only explicit `prepare_models` may contact allowlisted endpoints, with pinned nonempty digests.

### T-C3 explicit rename and verified drag-out actions (owner: path1, `orch-add-feature`)

Deps: T-C1.
Red: rename outside the indexed parent, collision, Windows-invalid name, or a Backpack drag that never produces a real file drop.
Green: rename is explicit, parent-confined, collision-safe, index-reflected; drag-out verified by a real file drop.
Security review mandatory: file paths plus user input.
Acceptance pinned: UI must not imply drag works before a real drop is verified.

### T-C4 measured visual, UI, and distribution gates (owner: path1, `orch-add-feature`)

Deps: T-C2, T-C3.
Red: rendering, vibrancy, keyboard reachability, reduced motion, dark/light, or empty/loading/error states fail on the real build.
Green: measured screenshot evidence recorded in docs/verification/, with packaging smoke at this stage but not a full-app release verdict.
Repeat distribution checks after Stage D; signing needs user credentials and authorization.
Acceptance pinned: measured fidelity stays separated from inferred design.

## Stage D: broaden remaining scope, ordered by representative-first priority

Each is `orch-add-feature`, each gated at Gate 2, each with its own research check before new dependencies.

### T-D1 bundled media local tools plus timestamped native preview delivery (owner: path1, `orch-add-feature`)

Deps: T-C2, T-A0 media-tool check.
Red: original short video and audio fixture do not return a seekable clip at the verified timestamp.
Green: measured transcript match and seek tolerance of two seconds against annotated fixture.
Reuse: `MediaBridge` external-tool overrides, digest checks, selected-root authorization, `media_url`, `parse_range_header`.
Security review mandatory: external process execution.

### T-D2 opt-in people search (owner: path1, `orch-add-feature`)

Deps: T-D1, explicit user consent for face registration.
Red: enabling `people_enabled` while `people_supported` is false must stay refused.
Green: real local people pipeline with explicit registration, deletion, and permission actions.
Acceptance pinned: no default-on face indexing.

### T-D3 screenshot and screen-region input (owner: path1, `orch-add-feature`)

Deps: T-D2.
Red: screenshot permission absent or denied must be visible and recoverable, not a crash.
Green: real captured screenshot indexed and retrieved on the real app.
Acceptance pinned: macOS permission handling is explicit and user-actionable.

### T-D4 additional supported formats (owner: path1, `orch-add-feature`)

Deps: T-D3.
Enumerate the agreed supported formats and reproduce actual missing-handler or false-success behavior before extending support.
Green: supported set extended with per-format tests, quarantine listing, and bounded resource limits from `CONTRACTS.md`.
Acceptance pinned: container, pixel, and deadline limits enforced, not documented.

## Cross-cutting rules for every task above

Each task runs TDD red, green, refactor, then measured coverage at or above 80 percent on baseline and affected modules, instrumenting the real tool with no estimated numbers.
Delegate implementation to the test-engineer/TDD role adopting the installed tdd-guide prompt, and delegate research rather than performing the pipeline's phases inline.
Each task then runs fresh independent code review, plus independent security review whenever the diff touches file paths, database access, cryptography, authorization, user input, or external processes.
The two reviewer sessions adopt the installed code-reviewer and security-reviewer prompts and inspect stable actual artifacts, not only builder narration.
Gate 2 requires an explicit user confirmation of the diff and the proposed conventional commit before any commit.
Proposed commit shapes only, not authorizations: `fix(watcher): canonicalize private roots across symlink aliases`, `feat(backpack): persist encrypted selections across restart`, `fix(native): reproduce and wire escape-hide with reopen proof`, `feat(search): prove semantic photo lane with recorded model identity`, `feat(media): bundle local tools with timestamped preview delivery`.
No-mistakes stays a separate, uninitialized gate.
Coverage tooling availability is itself unverified until T-A0 runs.

## Serialization and isolation rules

Native GUI work is one lane at a time, currently T-A3 then Stage C native gates.
Independent critics use separate build caches, so a critic never shares a target directory with the builder it judges.
Path1 owns Stage B, C, and D source; path2 and path3 keep their leases until their intake task merges.
Coordinator owns git, all other docs, and every merge.
All documentation owners write to the primary repository's docs/ directory, using explicit absolute paths even while code and build caches stay in leased worktrees.

## Deferred versus blocked

Deferred by user: Windows runtime validation, while Windows portability stays architecturally required.
Deferred on credentials: code signing and notarization.
Blocked on reference: parity against inaccessible reference material.
Blocked on tooling: any coverage claim before T-A0 proves instrumentation.
Handoff received: T-A2 is ready for delegated validation after Gate 1, with all existing WIP preserved and no commits authorized.
Historical Muse availability failures do not block the current user-selected Space Bunny reviews.
If a required Space Bunny review is unavailable, report that missing verdict explicitly without silently substituting another model.

## Gate 1 request

Approval is requested for this order and scope, in eight items.
1. T-A0 tooling and digest research check.
2. T-A1 watcher repair import and revalidation on both topologies.
3. T-A2 Backpack checkpoint validation, fresh reviews and native persistence proof.
4. T-A3 native launch intake, with escape-hide reproduced first.
5. Stage B representative fixture photo, OCR, document lanes with recorded model identity and lane scores.
6. Stage C keychain restart, whole-app offline, rename and drag-out, then measured visual and distribution gates.
7. Stage D media tools, people, screenshot, formats in that order.
8. Per-task TDD, 80 percent measured coverage, independent code review, security review where triggered, and Gate 2 before each commit, followed by exact CI and merge checks.

Gate 1 authorizes order and scope only; it authorizes no code commits by itself.
