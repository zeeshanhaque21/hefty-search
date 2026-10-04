# Real backend indexing handoff

Date: 2026-10-04.

The Space Bunny backend builder reports successful production-seam indexing and retrieval.
The coordinator inspected the persistent command logs and handoff and independently reran fixture checksum verification, but has not yet rerun the backend suite.
Fresh independent source/runtime review is required after the active settings-patch slice finishes.

## Executed builder results

| Gate | Result | Log |
| --- | --- | --- |
| Library tests | 154 passed | .local/backend/logs/36-lib-verify.log |
| Integration tests | 13 passed | .local/backend/logs/37-e2e-verify.log |
| Real-model index/query | One passed, 180.83 seconds | .local/backend/logs/38-semantic-verify.log |
| Clippy with warnings denied | Exit zero | .local/backend/logs/34-clippy-final3.log |
| Format | Exit zero | .local/backend/logs/35-fmt-final3.log |

Earlier failed commands remain in the logs rather than being relabelled as passing.
The integration target first failed on four out-of-range byte literals; distinct valid test-key seeds fixed compilation without weakening wrong-key assertions.

## Actual OCR retrieval

The generated scanned-invoice.png fixture was indexed using the build.rs-compiled Swift Vision helper through the production helper path.
The marker SCREENSHOT-9157 and amount 246.80 were found in extracted text, although the marker does not appear in the filename.
The record's OCR flag, returned snippet, and unchanged source bytes were asserted.
The source SHA-256 was 5447f11787bc154535505e41e2b815e16750e0be09df5408ec3f0b74fc8da94b.
An explicit negative control renamed a byte-identical copy to IMG_0042.png, which the current OCR eligibility rule rejects; that copy produced no OCR text or marker results.
This proves the positive retrieval depended on real OCR, but also identifies a naming-dependent OCR coverage limitation for future review.

## Actual visual index/query

The backend loaded the already downloaded public models and indexed the NASA photo and two geometric distractors.
The descriptive planet query returned visual-003.jpg first with a semantic match and semanticReady true.
Observed cosine values were 0.13070597 for the photo and -0.07018067/-0.04235294 for the distractors.
No descriptive query word appeared in the candidate filenames.
The positive gate requires real indexed vectors and fails rather than skips when models are missing.

Running the actual test exposed a circular readiness guard that prevented a fresh index from creating its first vectors.
It also exposed a 0.25 visual threshold that rejected the correct measured hit; the builder replaced it with 0.02.
That threshold has only this small fixture evidence, not broad quality calibration, and must not be advertised as validated for an arbitrary personal library.

## Other repairs and boundaries

The builder repaired punctuation loss in snippets and changed app-state reporting so one corrupt row can surface an error instead of preventing all UI state.
Encrypted reopen, wrong-key behavior, filters, path guards, pause/resume, and action tests are included in the integration handoff.
The coordinator ran `rtk proxy python3 scripts/verification/verify_fixtures.py .local/fixtures/manifest.json` and confirmed all eight original fixture checksums unchanged.
The tests use injected synthetic keys, not a proven OS-keychain round trip.
No launched macOS window, desktop performance, full audio/video feature, or reference-fidelity pass follows from these tests.

## Reproduction

From the project root, set CARGO_TARGET_DIR to the absolute .local/backend/target path and CARGO_BUILD_JOBS to 2.
Create .local/backend/tmp and set TMPDIR, TMP, and TEMP to its absolute path.
Run `cargo test --manifest-path src-tauri/Cargo.toml --locked --test backend_e2e indexes_a_generated_library_and_finds_content_by_body_text -- --exact --nocapture` before the full integration suite.
Run `cargo test --manifest-path src-tauri/Cargo.toml --locked --lib --test backend_e2e` for the non-model suite.
Run `cargo test --manifest-path src-tauri/Cargo.toml --locked --test backend_semantic_e2e -- --test-threads=1 --nocapture` only after the representative sample passes.
Use the existing project-root models/ cache; no duplicate model download is required.
