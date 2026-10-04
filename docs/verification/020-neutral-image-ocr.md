# Neutral-filename OCR retrieval

Date: 2026-10-04.

The backend no longer requires scan, invoice, or screenshot words in an image filename to perform OCR.
It uses the existing local Vision helper for supported images inside explicitly selected roots, retaining extraction bounds and nonfatal file errors.
Documents with a usable text layer are not unnecessarily sent through image OCR.
Missing helpers remain warnings, not invented text.

The builder first reproduced the neutral IMG_0042.png case failing its OCR flag assertion, then repaired the production eligibility predicate.
Real extraction finds SCREENSHOT-9157 and amount 246.80 without a filename match, with original and copied bytes unchanged.
A textless hash001.png control returns no invented text or marker match.

## Coordinator-executed checks

Representative command: `rtk proxy cargo test --manifest-path src-tauri/Cargo.toml --locked --test backend_e2e neutral_filename_image_is_ocr_indexed_and_found_by_body_text -- --exact --nocapture`.
Result: exit zero, one real neutral-filename OCR indexing/search test passed.

Full command: `rtk proxy cargo test --manifest-path src-tauri/Cargo.toml --locked --lib --test backend_e2e --test namespace`.
Result: exit zero, 161 library tests, sixteen integration tests, and six namespace tests passed.
Project-local backend build and temporary directories were used after the builder stopped using them.

The builder additionally reports format and clippy with warnings denied passing, with logs 90 through 103 and .local/backend/ocr-neutral-handoff.json.
No Windows OCR test or large-library performance measurement ran.
OCR now runs for more selected images, so the change is not advertised as performance-neutral at scale.
The expensive model suite and unchanged native transport probe were not repeated.
Required Muse backend acceptance remains rate-limited.
