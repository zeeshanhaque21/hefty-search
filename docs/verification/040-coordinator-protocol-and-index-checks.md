# Coordinator protocol and indexing checks

Date: 2026-10-04.

The protocol spike reproduced the earlier 404 with a stored directory path and returned real source bytes when the same selected input was stored as its canonical file path.
The regular-file refusal guard remains intact, with a regression preserving the directory-backed 404.
The coordinator first ran protocol_serves_the_real_source_bytes_for_an_indexed_id through the backend protocol target.
Result: exit zero, one actual selected-WAV byte-delivery test passed.

The coordinator then ran the cheap backend targets with locked dependencies and one test thread.
Results: 163 library tests, twenty backend indexing tests, eight media action/preview tests, seven protocol tests, six namespace tests, and four diagnostic spike tests passed.
Both exact cheap media persistence cases passed separately: encrypted occurrence reopen/cascade and reindex replacement.
Backend format and clippy with warnings denied passed.
No real-model load, ASR rerun, video embedding, or expensive backend media-recognition suite ran during these checks.

## Rescan and removal repairs

The old deletion test invented a folder identifier from a noncanonical path and added a duplicate folder row after indexing.
Its failure reproduced under the /tmp to /private/tmp alias topology, while production add_folders already canonicalized selections correctly.
The setup now removes the authoritative published identifier; this did not require weakening scope or path guards.

A separate real bug was reproduced: reconciling one selected root marked records from another root missing.
run_scan now uses folder-scoped missing-record reconciliation.
The actual background-driver regressions cover deletion, rescan, removal, surviving-original preservation, two-root independence, aliases, unknown-id safety, and media occurrence cascade.
Watchers and unreadable-folder partial-scan behavior are not established by these checks.

## Cached preview transcript

The media file row intentionally has no aggregate transcript to avoid duplicating span matches in retrieval fusion.
Occurrence previews previously read only that empty record text and hid the selected cached transcript.
The repair resolves trusted ownership first and reads only the selected sealed span through the existing bounded preview-text helper.
Tests cover distinct spans, textless frames, bare file identifiers, multibyte truncation, and unchanged document previews.
Seeded transcript tests prove cache reading and bounds, not new transcription quality.

## Production callback admission gap

Source inspection after the passing helper tests found production lib.rs spawning a worker before serve_media acquires its four-request permit.
That bounds serving work but does not bound thread creation under a burst.
The coordinator has assigned a disjoint repair to acquire admission before spawn and test the actual shared dispatcher, including permit release and bounded responses.
The earlier helper pass is not claimed as complete asynchronous production admission proof.
The registration diagnostic is source-level only, not a rendered webview protocol test.
Native routing, Windows runtime, independent Muse review, and whole-app acceptance remain open.
