# Coordinator production publication and native build

Date: 2026-10-04.

The publication owner retracted the earlier copied-test-path proof and replaced it with publish_store_corpus.
Foreground refresh_index and background scan completion both call that shared store-snapshot/build/install function.
It acquires the publication gate before reading records, builds without holding the SQL connection, installs under the index write lock, and advances the generation.
The now-unused prebuilt-only wrapper is removed.

The owner removed only the actual shared helper's gate acquisition and observed the unchanged new regression fail with exit 101.
The gate was restored with byte-identical source readback.
That falsifier detects production guard removal, unlike the earlier copied closure.
The regression checks the held gate while an actual publication is parked and releases/joins its worker before asserting, preventing a failed assertion from stranding it.
It does not independently detect moving acquisition after load_all; the before-load placement is source-inspected, and no forced full start_scan-thread interleaving is claimed.

## Coordinator actual representative and gates

The coordinator first ran state::tests::the_production_pipeline_blocks_a_second_publisher_before_it_reads_the_store exactly.
Result: exit zero, one test passed, 164 filtered cases.
The test name is broader than its dynamic check; the acquisition-before-store-read limit above remains explicit.

It then ran each named backend target with locked dependencies, Cargo offline, a build-local ORT root, project-local temporary paths, and one test thread.
Results: 165 library, twenty-five backend indexing, six namespace, eight preview/action, seven protocol, four diagnostic spike, and seven dispatcher cases passed.
Backend format and clippy with warnings denied passed.
No actual model-session load, ASR, or expensive media-recognition suite ran.

After the production helper extraction, the coordinator also reran corpus_transport, media_transport, and transport.
Results: one, nine, and nineteen cases passed respectively, totaling 29 production-wrapper cases with no failures or ignores.
Probe format and clippy passed; the generated original-icon build-script notice is not a Rust lint failure.

## Actual current-source bundle

The coordinator ran scripts/build-native.py with --ort-lib-location selecting the already cached runtime for this Mac.
The helper invokes the real pnpm tauri build --debug --bundles app --no-sign command with Cargo offline and no global machine-specific Cargo override.
Result: exit zero, one unsigned debug app built at .local/backend/target/debug/bundle/macos/Hefty Search.app.
The reported bundle size is 107.43 MiB.
The coordinator then reran the actual app structure checker: exit zero, 21 checks passed and zero failed.

Earlier it ran all 24 checker regressions and all 22 build-helper selection/flag regressions successfully.
The helper rejects unsupported --target rather than silently ignoring it and validates inherited as well as explicit runtime roots.
Those helper fixtures establish selection/control behavior, not runtime-library ABI or archive checksum integrity.
The actual runtime is an existing locked-version cache input, not a freshly re-checksummed download.

The independent app identifier, ARM64 executable, static ORT linkage, platform dependencies, and ad-hoc/unsigned structure are checked.
The app was not launched.
This is not native scheme execution, rendering, OS keychain acceptance, minimum-OS runtime validation, signed distribution, or whole-app completion.
Required Muse review still has no verdict, and Windows execution remains deferred rather than passed.
