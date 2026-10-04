# Unsigned native bundle link failure

Date: 2026-10-04.

The coordinator checked the installed Tauri build help before attempting the real deliverable.
The CLI supports --debug, --bundles, and --no-sign.
It then ran `rtk proxy pnpm tauri build --debug --bundles app --no-sign` with project-local target/tmp paths, two Cargo jobs, and CARGO_NET_OFFLINE true.
Result: exit one, no app bundle pass claimed.

The linker failed while building libhefty_search.dylib and referenced ort_sys::link_error::__TRIGGER_GENERIC.
clang reported a linker-command failure and Cargo could not compile the backend library for the application build.
The duplicate libSystem linker warning is not identified as the fatal cause.
The successful test targets do not establish that the production native library can link.
The historical compiled executable likewise does not validate this new bundle attempt.

## Bounded diagnosis

A paused Space Bunny inference owner now owns a disjoint fifteen-minute packaging diagnosis over the manifests, build script/config, and project-local bundle artifacts.
The ranked hypotheses are offline runtime-library lookup, test-only Cargo feature unification, and native link/runtime-path configuration.
The owner must reproduce the exact failure, change one variable at a time, and rerun the same actual bundle command.
It may not remove inference, disable the relevant crate type, fake runtime readiness, or silently switch to network access to hide the missing dependency.
Any needed new public runtime download requires a concrete version/URL and nonempty checksum before proceeding.

A produced unsigned debug app must have the independent identifier, ARM64 executable, and auditable internal/system runtime dependency paths.
No signed release, notarization, native launch, OS-keychain access, model download, ASR run, or personal-file indexing is part of this assignment.
The locked desktop remains a separate native rendering gate even if packaging succeeds.
Evidence belongs in .local/native-bundle/handoff.json and its incrementally written logs.
