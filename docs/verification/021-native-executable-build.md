# Native macOS executable compilation

Date: 2026-10-04.

The coordinator compiled the actual native executable without network access.

Command: `rtk proxy cargo build --manifest-path src-tauri/Cargo.toml --locked --offline --bin hefty-search`.
Result: exit zero, dev-profile build finished successfully.
The build used the completed worker's .local/backend/target cache, CARGO_BUILD_JOBS=2, and project-local temporary directories.
No frontend build or active visual-builder source was modified by this command.

Artifact: .local/backend/target/debug/hefty-search.
Observed format: Mach-O 64-bit executable arm64.
Observed size: 111002704 bytes.
SHA-256: 55a7cfa439ae28ee352e4e370ed80629d652b5d79b74361834a5cf9aef2c410c.
The generated binary remains ignored rather than being committed.

## Boundaries

This is a debug native executable, not a bundled, signed, or distributed .app.
It was not launched, so no OS-keychain round trip, rendered native window, desktop transparency, or interaction pass is claimed.
The compile used the existing frontend distribution; it does not accept the active visual-repair slice.
Native visual inspection remains blocked by the locked macOS console.
Windows runtime and packaging remain unverified.
