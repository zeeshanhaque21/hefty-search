# Native-size viewport failure

Date: 2026-10-04.

The visual builder reports round-three typecheck and lint clean, 174 unit tests passing with one capture-generation skip, five browser E2E tests passing, and a successful build.
It removed the persistent Details bar, changed photo result headings to Images without changing photo filters, and repaired fourteen React act warnings without suppressing console output.
The coordinator has not yet rerun that full round-three suite.

## New coordinator reproduction

The configured native window is 720 by 460 and is not resizable.
The coordinator added tests/ui/e2e/native-layout.spec.ts to exercise that exact viewport rather than relying on the existing larger captures.

Command: `rtk proxy pnpm test:e2e --grep 'configured native viewport'`.
Result: exit one, one browser test failed.
Resting and results bounds passed, but opening filters pushed the results panel bottom to 581.171875, outside the 460-pixel window.
The assertion failed before any broad suite ran.

The coordinator visually inspected .local/native-layout/03-filters.png and confirmed that the expanded filters leave the result content clipped at the bottom.
The synthetic browser notice also overlaps the top of the narrow search pill, so the review harness itself needs responsive placement.
That notice is not part of the real native backend and must remain an honest fixture label rather than being silently removed.

Space Bunny is repairing short-height layout and fixture-banner placement with the actual failing regression.
It must keep results, filters, errors, and Backpack reachable without relaxing the viewport assertion or changing another owner's native configuration.
Current UI WIP is not claimed to pass the complete browser suite while this failure remains.

## Native effect preflight

The installed Tauri 2.12.1 schema supports WindowConfig.windowEffects, requiring a transparent window, and macOS popover/sidebar materials with an active state.
The existing native configuration already has transparent=true and macOSPrivateApi=true.
No native window effect was enabled or visually accepted in this preflight.
A full-window effect may produce a glass rectangle where the reference has separate pill and sheet shapes, so schema support alone does not justify a parity claim or a blind configuration fix.
Actual OS paint and native keychain behavior still require a launched app, with native visual inspection blocked by the locked console.

Required independent Muse acceptance remains rate-limited.
