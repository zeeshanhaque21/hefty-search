# First backend handoff and repair assignment

Date: 2026-10-04.

## Builder-reported evidence

Space Bunny reports successful dependency fetching, a compiled Swift helper producing real Vision OCR for a generated invoice image, and generated original app icons.
The coordinator has not independently rerun those helper and icon checks.
The builder reports no successful Rust application build, no executed Rust unit tests, no index-to-query smoke, no restart smoke, and no OS keychain round-trip.
Real inference has not been exercised through the backend bridge.
Written tests are not treated as executed test evidence.

## Known failures and missing behavior

The last builder compilation was blocked by inference manifest compilation errors, whose current resolution remains unverified.
The backend also has known shortcut API, archive borrowing, and nonce-counter call-site compilation defects.
Audio/video extraction, automatic file watching, legacy binary office formats, and non-macOS global shortcuts remain incomplete or explicitly unsupported.
Windows runtime validation remains deferred, not passed.

## Repair assignment

The same Space Bunny backend worker owns src-tauri/** and ignored .local/backend/** artifacts.
It must repair its compilation errors, run format/tests/clippy, and produce a representative real selected-fixture index-to-query smoke before independent review.
The smoke must use production indexing and search seams rather than manually seeded record mocks.
OCR queries, source checksums, encrypted storage, reopening, corruption behavior, filtering, and action safety require actual runnable evidence.
Missing models must remain explicitly lexical-only until real inference is validated.

## Coordinator-executed safety correction

The coordinator confirmed that src-tauri/src/lib.rs reads HEFTY_INDEX_DIR and HEFTY_MODEL_ROOT.
The development gate runner previously set HEFTY_DATA_DIR, which the backend does not read.
The runner now uses the real variable names, a separate .local/integration/target, and project-local TMPDIR/TMP/TEMP paths.
No native launch was executed with the old variable name, so no personal index access is claimed to have occurred.

Executed: `rtk proxy env PYTHONDONTWRITEBYTECODE=1 python3 scripts/verification/test_gate_environment.py`.
Result: one environment-isolation test passed.
This verifies the verification helper's environment construction only, not the desktop application.
