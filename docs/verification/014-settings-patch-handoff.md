# Atomic settings patch handoff

Date: 2026-10-04.

The backend builder reproduced the captured partial-settings payload through the production Tauri wrapper, which originally rejected the missing reducedMotion field.
It implemented SettingsPatch with optional camelCase fields and strict unknown-field rejection.
Explicit false values apply, omitted values remain unchanged, and the backend preserves its own peopleSupported capability even if echoed by the client.
Validation, persistence, and publication occur under the settings mutex in that order.
The builder reports that failed persistence leaves the prior in-memory settings intact.

## Builder-executed results

| Gate | Result |
| --- | --- |
| Backend library tests | 158 passed |
| Backend integration tests | 13 passed |
| Production-wrapper IPC probe | 14 passed |
| Frontend tests | 159 passed, one capture-generation test skipped |
| Format and clippy with warnings denied | Exit zero |

The native patch test used the actual captured adapter payload, preserved omitted non-default settings, returned the complete authoritative settings state, and reopened the persisted result.
Concurrent independent patches retained both changes in memory and on disk at the AppState mutex layer.
MockRuntime is not Send, so that concurrency test is not a concurrent-webview claim.
Two previously skipped desired settings tests are now enabled; the remaining skip is explicitly gated capture generation rather than an unimplemented feature.
The earlier rejection reproducer was replaced by desired acceptance, not retained as a test requiring the bug.

Logs 40 through 52 and .local/backend/settings-patch-handoff.json preserve the executed commands without overwriting the core indexing evidence.
Fresh Muse backend/native transport review is active and will independently judge both the indexing core and settings repair.
Real semantic/OCR routes were unchanged and their expensive suite was not repeated for this settings-only handoff.

## Verification-runner correction

The coordinator added an explicit --include-real-models switch for expensive inference and backend model suites.
Default development checks now select the non-model targets rather than accidentally repeating a long download/integrity suite.
An initially failing helper test was added, then both helper tests passed after implementation.
This verifies command selection and environment isolation, not the app or models.
