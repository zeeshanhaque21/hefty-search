# First frontend development gate

Date: 2026-10-04.

## Coordinator-executed checks

`rtk proxy python3 scripts/verification/run_gate.py --phase frontend --timeout 300`

| Check | Result |
| --- | --- |
| pnpm typecheck | Exit 0 |
| pnpm lint | Exit 0 |
| pnpm test | Exit 0, seven test files and 93 tests passed |
| pnpm build | Exit 0 |

Exact commands, exit codes, durations, and local log paths are in gate-20261004T090129Z.json.
The builder additionally reports three passing Chromium E2E tests; that report is not represented as a coordinator-executed E2E run.

## Visually inspected

The coordinator inspected .local/e2e-results.png and the public reference extraction docs/references/frontend/crop-panel.png.
The browser implementation is explicitly labelled synthetic fixture preview.
The reference demonstrates a highly transparent glass panel over a blue desktop, while the current browser fixture view has a relatively opaque white/gray surface and additional persistent scope controls.
These observations require matched-scale independent comparison and native compositing checks, not a pixel-parity pass.
The original hero-search-poster.webp is wallpaper without an app panel and cannot be used alone as a UI reference.

## Known incompleteness from the builder

- External desktop drag-in and Backpack drag-out are not wired.
- Remove-from-index is not wired.
- People search remains explicitly unavailable.
- A native panel-hide command is missing.
- Image-file query selection is not exposed.
- Backpack is currently in-memory.
- Native integration and real indexed search are not covered by browser fixture checks.

## Independent review

A fresh Muse Spark 1.3 Free critic is reviewing source, tests, and available actual/reference images.
Its report will be saved as docs/reviews/001-ui-review.md.
No whole-app completion or Windows validation is claimed.
