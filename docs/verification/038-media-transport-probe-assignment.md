# Media transport probe assignment

Date: 2026-10-04.

The frontend media owner is implementing typed timestamp/poster support, native media URL vetting, and real selected-fixture browser playback/seek.
The fresh backend protocol owner is separately repairing source delivery and production registration.
The coordinator has granted a third, disjoint harness lane under scripts/verification/ipc-probe/ to validate their native metadata boundary.
No worker in that lane may edit frontend or backend production source.

## Existing harness coverage hypothesis

After the application graph returned no probe functions, bounded source inspection found build_app registering only search, image_search, and update_settings.
The transport suite nevertheless invokes get_preview, remove_folder, and rename_file and treats errors lacking invalid args as evidence that named parameters bound.
An unknown-command error could satisfy those assertions without reaching a production wrapper.
This is a source-level coverage hypothesis pending an actual failing dispatcher regression, not a claim that those production commands themselves are broken.
The earlier fourteen-test pass does not by itself settle coverage of the unregistered scalar commands.

The harness builder must first reproduce unknown-handler versus real binder rejection, register the actual covered production wrappers, and strengthen outcomes so unknown commands cannot masquerade as successful deserialization.
It must then send a selected-source timed media identifier through the production get_preview wrapper and verify the additive timestamp and source URL fields.
Generated frontend captures remain read-only; manually seeded transport fixture IDs must be labeled as such rather than called byte-for-byte adapter output.

## Verification boundaries

The transport fixture uses project-local selected synthetic media bytes and FixedKeyProvider, never personal files or the OS keychain.
Seeded occurrence text and timestamps prove serialization/resolution only, not ASR or semantic indexing.
No Finder, external-player action, real model load, speech recognition, native browser window, or port-bound service is needed for this harness.
Working Tauri command macros under MockRuntime do not establish rendered native playback or actual OS protocol behavior.

Expected evidence is .local/ipc-media/handoff.json with actual test counts, source hashes, negative controls, and preserved prior cases.
Frontend fixture playback, backend byte-range delivery, native rendering, independent Muse review, bundled tools, and whole-app acceptance remain separate gates.
