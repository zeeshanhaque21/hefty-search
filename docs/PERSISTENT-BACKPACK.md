# Persistent Backpack slice

Tracking: issue #10, follow-up to merged baseline PR #9.
The user's latest instruction selects Space Bunny builders and separate fresh-context Space Bunny critics.
This is independent-context review, not cross-model acceptance.

## Scope

Reuse the existing Backpack UI and native encrypted store.
Persist backend-authorized record identifiers rather than plaintext paths or transient frontend snapshots.
Reopening the store and remounting the interface must restore authorized existing selections.
Adding an existing entry is idempotent, and removal/clear never modifies source files.
Missing, deleted, or revoked-root records must not expose unauthorized stale metadata or authorize file actions.
Use existing action resolution for open/reveal and preserve occurrence identity where supported.
Errors must be visible and failed writes must not be reported as successful persistence.

## Acceptance

First prove a real selected fixture index/search/add/reopen/list/remove flow with unchanged source checksums.
Use FixedKeyProvider and inspect persistent bytes for fixture path/name phrases.
Test duplicate additions, clear, unknown identifiers, selected-root revocation, and failed writes.
Add frontend transport, restore, and truthful-error regressions through existing test seams.
Run actual production command-wrapper coverage if new IPC commands are introduced.
Then run affected suites, typecheck/lint/build, Rust format/clippy, and an independent-context critic.

## Exclusions

Do not add payments, licensing, personal-file access, new model downloads, people search, or watcher changes.
External native drag-out is a separate gate and must remain truthfully unsupported until real native delivery is verified.
Native window/keychain and reference parity are not accepted by these tests.
Windows runtime validation remains deferred, while portable validation remains required.
