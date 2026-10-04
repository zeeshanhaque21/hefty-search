# Fixture baseline

Date: 2026-10-04.

## Executed

`rtk proxy python3 scripts/verification/generate_fixtures.py --output .local/fixtures`

Created eight original source files, expected-query annotations, source SHA-256 values, and a selected-root escape fixture.
The selected test library is .local/fixtures/library.
The outside-root sentinel is generated fixture data, not a personal file.

`rtk proxy python3 scripts/verification/verify_fixtures.py .local/fixtures/manifest.json`

Result: PASS, eight original fixture checksums unchanged.

## Limits

This verifies fixture generation and a source-preservation baseline only.
It is not proof of application indexing, OCR, semantic search, native integration, or end-to-end UI behavior.
Visual fixtures are original geometric images, not representative camera photographs.
Add a provenance-verified photo and annotated media fixture before claiming broader photo/media quality.

## Added photograph

A NASA Apollo 17 Earth photograph was downloaded into the ignored library as visual-003.jpg using aria2c.
The image was visually inspected and contains Earth against black space without overlaid text.
Its source, computed checksum, size, dimensions, and semantic-only expected query are recorded in photo-fixture.json.
This adds a real photograph alongside the geometric distractors.
Its semantic retrieval has not yet been tested.

## First independent review

Muse Spark 1.3 Free reviewed the design and acceptance contracts in docs/reviews/000-contract-review.md.
The source-independent verdict was conditional fail because semantic readiness, fusion, errors, bounds, encryption, and path rules were underspecified.
The coordinator tightened those contracts in docs/CONTRACTS.md and docs/ACCEPTANCE.md.
Implementation conformance and a fresh source/runtime review remain pending.

## PR aftercare

PR 1's full body was read back with gh-axi and contains the issue tracking and explicit limits.
It has no evidence images to repair yet.
no-mistakes axi status reported that its repository gate is not initialized.
No no-mistakes pipeline run was launched or parked, and this is not reported as a successful pipeline verification.
