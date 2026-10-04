# Coordinator settled browser evidence

Date: 2026-10-04.

The earlier video captures displayed a transient native Chromium buffering glyph despite readyState four and a fully buffered paused source.
The evidence owner measured unchanged media state while the painted screenshot changed and eventually stabilized.
The new test waits for decoded/nonseeking target state and consecutive byte-identical element captures before frame assertions and screenshots.
It rechecks seek state after the paint wait and fails within a bounded deadline.
This is evidence stabilization, not a product fix or CSS masking of native controls.

The coordinator first ran the real clip decoding/seek case alone.
Result: exit zero, one test passed.
It then ran typecheck, lint, unit tests, browser E2E, and build.
All returned exit zero: fifteen unit files, 228 passing tests plus one capture skip, twelve browser cases, and a successful web build.
Unit stderr was empty; Playwright emitted only the known NO_COLOR/FORCE_COLOR warning.
Both selected media source digests remain unchanged.

## Visually inspected artifacts

The coordinator inspected all four generated images in docs/evidence/browser-media/.
video-occurrence.png shows the expected blue-square frame, 0:07 paused controls, the 7-second result badge, caption, and desktop results/preview layout without the earlier glyph.
decoded-frame.png shows the same actual decoded frame without overlays added by the test.
compact-720x460.png shows the caption and controls inside the compact browser viewport while intentionally hiding the results strip and allowing metadata scrolling.
audio-user-playback.png shows the pause control after a real click, with the real WAV's 0:08 duration.

The fixture warning is visible and all displayed paths are synthetic /fixtures paths.
The metadata's semantic match label is also fixture input, not proof of real retrieval or embeddings.
The poster JPEG is a test input extracted from the selected clip, not proof the browser exercised encrypted backend frame persistence.
Audio is deliberately not paint-stabilized by pausing; its user-click playback behavior remains real.

These are browser captures using Vite loopback source delivery.
They do not establish native hefty-media routing, reference pixel parity, OS glass, real-person/library indexing, ASR, or whole-app acceptance.
The prior .local captures remain historical artifacts rather than being overwritten and relabeled.
PR image links must be pinned to their actual evidence commit and verified through the logged-in PR browser surface after push.
