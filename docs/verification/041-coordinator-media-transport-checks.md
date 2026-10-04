# Coordinator media transport checks

Date: 2026-10-04.

The harness builder reproduced Command get_preview not found while the old scalar tests treated the absence of invalid args as a successful binding signal.
The harness now registers the actual get_preview, remove_folder, and rename_file production wrappers alongside search, image_search, and update_settings.
Strengthened handler and negative-control assertions prevent unknown-command errors from masquerading as parameter-binding success.
This corrects the earlier scalar-coverage claim without changing those production wrappers.

The coordinator's first timed-audio representative failed with exit 101 because its old assertion still required textKind none after the backend transcript repair.
The coordinator replaced that obsolete expected gap with exact selected cached-span text, textKind text, and truncated false assertions.
The same representative then passed: exit zero, one test, eight filtered cases.
The full transport gate passed nineteen captured-envelope/handler tests and nine media metadata tests, with zero failures or ignores.
Harness format and clippy with warnings denied passed; Cargo emitted a build-script notice for the generated original app icon, not a Rust lint failure.

## Fields and selected sources

The production Tauri wrapper serializes timestampSeconds, encoded opaque localUrl, bounded selected transcript text, and optional cached JPEG thumbnailUrl.
Duration does not masquerade as createdAt.
Bare identifiers omit seek offsets, invalid occurrences yield typed errors, removed-folder occurrences no longer resolve, and oversized sealed frame data is omitted rather than truncated.
The WAV and MP4 fixture copies use real selected source bytes; occurrence text, offsets, video duration metadata, and vectors are explicitly seeded transport inputs.
No ASR, embedding, or frame extraction occurs in this probe.
Generated frontend captures were not hand-edited, and the probe's independent lockfile was updated by Cargo rather than manually.

The coordinator corrected the stale harness README that still described partial settings as a known blocker.
It now documents typed atomic SettingsPatch behavior, actual registered scalar handlers, project-local temporary paths, and the media fixture prerequisites.
The gate-selection tests first reproduced two missing targets, then passed all six cases after adding diagnostic protocol and actual media transport coverage.
Command-selection tests do not imply that a future full runner invocation has already passed.

## Acceptance boundary

The harness uses real Tauri command macros and dispatcher serialization under MockRuntime with FixedKeyProvider.
It does not launch a webview, exercise OS keychain access, fetch protocol source bytes, or establish real-app registration parity.
The passing backend byte tests, browser playback tests, and this wire test are complementary boundaries, not one continuous native playback E2E.
Required fresh Muse acceptance, native rendering, Windows execution, and bundled media-tool validation remain open.
