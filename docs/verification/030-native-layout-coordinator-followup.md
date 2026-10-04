# Coordinator native-size layout follow-up

Date: 2026-10-04.

The coordinator reran the repaired standard native-size browser workflow before broader checks.
Command: `rtk proxy pnpm test:e2e --grep 'configured native viewport'`.
Result: exit zero, one test passed.
The coordinator then ran pnpm typecheck, lint, test, test:e2e, and build through rtk.
All returned exit zero: thirteen unit-test files, 174 passing tests, one capture-generation skip, eight browser E2E tests, and a successful production web build.
Unit-test stderr was empty.
A follow-up representative browser run showed Node's NO_COLOR/FORCE_COLOR conflict warning, not a React act warning or an application failure.
These counts cover the standard repaired viewport flow before the new expanded-metadata case below was added.

## New expanded-state failure

The existing hit-test helper accepted any nearby button or select at a control's centre.
The coordinator tightened it to require the actual intended control, or one of its descendants, to receive the hit.
It also added a real browser case opening Count, status and shortcuts inside the filter sheet at 720 by 460.

Command: `rtk proxy pnpm test:e2e --grep 'expanded filter metadata'`.
Result: exit one, one actual test failed.
The thumbnail bottom was 438.6875 while the scroll-port bound was 403 including the assertion tolerance.
The coordinator visually inspected .local/native-layout/06-expanded-metadata.png and confirmed a clipped thumbnail and hidden filename.
The outer panels still fit, so a viewport bounding-box check alone does not establish readable result content.
Space Bunny is repairing this expanded state without hiding the metadata or relaxing the full-thumbnail/filename checks.
The current full browser suite is not claimed green while this new regression remains.

The prior builder geometry table also described a filename at 411 through 427 as inside a scroll port ending at 405.
That table is internally inconsistent and must not be used as proof of readable content.
Current runnable assertions and newly derived browser bounds take precedence over copied geometry numbers.

## Independent review

The required fresh Muse final-panel review, session ses_ef8c06744ffewi5IraoLSp1Ud0, returned Rate limit exceeded. Please try again later.
It produced no review verdict or reset time.
No substitute model was used and no independent acceptance is inferred from the coordinator checks.

## Gate coverage

Two new coordinator runner tests first failed because cheap media action/protocol regressions and explicit real-media opt-in were absent from the verification plan.
After the command-selection repair, all five runner tests pass.
Default backend checks now include action/protocol cases and exact cheap encrypted-store regressions.
Real media recognition remains under --include-real-models, while expensive diagnostic profiling is not a default gate.
This proves command selection, not execution or success of the currently unfinished protocol tests.

Native OS paint, native-window inspection, Windows execution, media playback, and whole-app independent acceptance remain open.
