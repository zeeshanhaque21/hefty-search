# Coordinator panel correctness checks

Date: 2026-10-04.

The coordinator first ran `rtk proxy pnpm test:e2e --grep 'panel searches, narrows, previews and dismisses'`.
Result: exit zero, one representative rendered search/filter/preview/dismiss workflow passed.
It then ran typecheck, lint, test, test:e2e, and build through pnpm.
All commands returned exit zero: thirteen unit-test files, 172 passing tests, one explicit capture-generation skip, five browser E2E tests, and a successful production web build.
These are coordinator-executed results for the completed round-two UI changes, not estimates from the handoff.

## Visually inspected captures

The coordinator inspected .local/ui-visual-round2/01-resting.png, 02-results.png, and 08-native-mode-transparent.png directly.
The search pill, detached result sheet, compact thumbnails, and floating Backpack control are visible.
The round-two resting capture still has a persistent full-width Details bar below the Backpack control, so the claim that its only chrome is pill, sheet, and Backpack is inaccurate.
The photo result heading also reads PHOTOS rather than the inspected reference heading IMAGES.
Space Bunny is repairing those two residual resting-state differences without removing access to the settings/indexing controls or hiding active errors.
No exact pixel-parity claim is accepted.

The native-mode capture is a Chromium paint/transparency test, not a launched Tauri window.
Native bundle configuration already enables transparent and macOSPrivateApi; OS window effects and rendered native glass remain unverified.
The fixed native window is 720 by 460, so browser captures at a larger viewport do not establish native-window layout fit.
A browser geometry check at that viewport is still needed, followed by actual native inspection after desktop unlock.

## Poll freshness repair

Controlled getState polling through the real React hook reproduced stuck search results after indexing became terminal and after verified models became ready.
The repair refreshes once on those availability transitions while preserving zero additional searches for progress-counter-only ticks.
The five poll tests pass in the coordinator's unit run.
The backend still needs an observable corpus revision to detect changes that start and finish entirely between polls; idle-to-idle state alone cannot signal them.
That API work is not claimed to be implemented by the frontend-only fix.

## Ownership clarification

Commit 676910c and the later WIP checkpoints were coordinator-created under the standing instruction to push WIP immediately.
The visual worker did not stage, commit, or push them, and the coordinator did not discard its work.
No unknown third writer is inferred from those checkpoint commits.

Required fresh Muse acceptance remains rate-limited.
Windows runtime and inaccessible reference states remain outside the verified scope.
