# Unicode snippet panic regression

Date: 2026-10-04.

Space Bunny reproduced a real panic using a generated unicode.txt file indexed through the production worker and encrypted store, then queried through search_impl.
The file contained repeated U+0130 characters followed by needlemarker, which was absent from its filename.
The panic reported start byte index 2941 beyond the original string length 2014.

The old implementation found a byte offset in a lowercased copy and used it to slice the original text.
U+0130 expands during lowercasing, so the transformed offset can exceed the original string length.
Character-boundary snapping alone did not repair that coordinate mismatch.

The builder added a stdlib-only mapping from the lowercase stream back to original character boundaries before computing the snippet window.
It preserved the original punctuation and tested expanding characters, emoji, CJK text, uppercase queries, and edge positions.
The change does not implement locale-specific full case folding or introduce a new dependency.

## Coordinator-executed checks

The coordinator first ran `rtk proxy cargo test --manifest-path src-tauri/Cargo.toml --locked --test backend_e2e snippet_survives_body_whose_lowercase_is_longer_than_the_original -- --exact --nocapture`.
Result: exit zero, one real indexing/query regression passed.

The coordinator then ran `rtk proxy cargo test --manifest-path src-tauri/Cargo.toml --locked --lib --test backend_e2e --test namespace`.
Result: exit zero, 161 library tests, fourteen integration tests, and six namespace tests passed.
The completed worker's project-local backend build cache and temporary directory were reused after its test run ended.
The expensive model suite, frontend suite, and IPC probe were not repeated for this snippet-only change.

The builder also reports format and clippy with warnings denied passing, with its reproduction and repair logs 70 through 85.
Its persistent handoff is .local/backend/unicode-handoff.json.
Fresh independent backend acceptance remains rate-limited, and no native-window or keychain pass is inferred.

## Next OCR coverage slice

The earlier real OCR negative control demonstrated that the same invoice bytes receive no OCR solely when renamed to IMG_0042.png.
Space Bunny is now replacing that filename-dependent eligibility with bounded extraction for supported images under explicitly selected roots.
The desired neutral-filename OCR regression must fail first and then use the actual Vision helper, not ground-truth text inserted into the index.
This new slice is not yet reported as passing.
WIP commit 80da005 also preserves two in-progress OCR coverage regressions added after the coordinator's 161/14/6 run.
Those new tests are not included in the reported passing totals, and the entire WIP commit is not claimed to have passed the backend suite.
