# Independent native namespace handoff

Date: 2026-10-04.

Space Bunny corrected the bundle, index-path, and keychain-service namespaces to com.zeeshanhaque.heftysearch.
APP_IDENTIFIER in lib.rs is the common constant for the default data-directory basename and derived keychain service.
The configuration regression reads the actual tauri.conf.json identifier and detects drift from the constant.
The model root remains beneath the independent app directory.

## Builder-executed checks

Six namespace tests, 158 library tests, thirteen indexing integration tests, and fourteen production-wrapper IPC tests passed.
Format and clippy with warnings denied returned exit zero.
The builder temporarily restored the old configuration identifier as a negative control and observed three failing tests before restoring the approved identifier.
The real-model suite was not repeated because this change does not touch inference.
Persistent commands and outcomes are in .local/backend/namespace-handoff.json and logs 60 through 69.

No personal/reference index or keychain entry was inspected, opened, migrated, or deleted.
The regression checks the service name without constructing a keyring entry or reading credentials.
Data under any old namespace is left untouched and is not automatically imported into the new app.
An explicitly authorized migration would be a separate task, not part of this validation run.

## Remaining gates

The source and configuration checks do not prove the identity of a built macOS application.
A native build, launched window, and real OS-keychain round trip remain unverified.
Fresh independent backend review remains blocked by Muse rate limits, and native visual inspection remains blocked by the locked console.
Commit 3d31566 contains the primary namespace correction; the later tightened regression assertions require their own preservation commit.
