# Merge the tested development baseline

User-requested incremental landing of abbe816 plus the clean-checkout manifest and actionable readiness-message fixes.
Active watcher/offline/helper work is deliberately excluded and continues on PR #1.
This is not a completed app, signed release, pixel-parity verdict, or whole-app independent acceptance.

## Verification

- Coordinator isolated-baseline inference: 66 passed, seven explicitly ignored, zero failed.
- Both missing/corrupt model actionable-error regressions pass.
- Prior exact baseline frontend CI passed; this PR has its own frontend check.
- Existing native/backend/browser evidence remains scoped in docs/verification/.
- Details: docs/verification/057-incremental-baseline.md.

## Open gates

Required fresh Muse review remains rate-limited without a verdict.
Native rendering/playback/keychain, signed distribution, unavailable reference states, and Windows runtime are not accepted.
Keep issues #2, #3, #4, #5, #6, #7, and #8 open for unfinished scope.
PR #1 preserves the follow-up implementation.
