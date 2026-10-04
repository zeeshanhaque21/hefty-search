# Native transport reproduction and adapter repairs

Date: 2026-10-04.

## Builder-executed transport proof

Space Bunny captured the actual tauriBackend invoke payloads and fed them through production Tauri command wrappers using a standalone MockRuntime probe.
The probe used AppState::open_for_test with a fixed synthetic key and missing-model directory, not the OS keychain or personal files.
This is production argument-deserialization proof, not a launched webview or full native UI run.

The original search payload failed because query was a string where the command expected SearchQuery.
The original image_search payload failed because the required request object was absent.
Wrapping search in query and image_search in request allowed both real handlers to run.
Search returned a truthful lexical-only response; the fake image path produced a handler-level notFound error after successful binding.

## Backend gap reproduced

An actual partial update_settings payload was rejected for a missing reducedMotion field.
The backend must implement the atomic patch contract; the frontend must not fetch and resend stale full settings.
Two desired patch tests remain skipped and are not counted as passing.
The screenshot-search handler returns a warning that capture is not implemented, not proof of functioning capture.

## Reported checks and reproducibility work

The builder reports typecheck, lint, and web build passed, with 157 unit/component tests and two skipped tests across eleven files.
Its production-wrapper probe passed nine tests.
The coordinator has not yet rerun or independently reviewed this adapter slice.
The original probe lived under ignored .local/frontend-ipc/; its original source, captures, and clean-checkout recipe are now being promoted to scripts/verification/ipc-probe/.
Build output and command logs must remain ignored rather than copied into the tracked helper.
