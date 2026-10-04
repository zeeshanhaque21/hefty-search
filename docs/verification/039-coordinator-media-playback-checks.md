# Coordinator media playback checks

Date: 2026-10-04.

The coordinator first ran the real clip browser workflow through `rtk proxy pnpm test:e2e --grep 'a real clip decodes'`.
Result: exit zero, one selected-fixture video decoding and timestamp-seek workflow passed.
It then ran pnpm typecheck, lint, test, test:e2e, and build through rtk.
All commands returned exit zero: fifteen unit-test files, 209 passing tests, one capture-generation skip, twelve browser E2E tests, and a successful web build.
Unit-test stderr was empty; browser stderr contained only the known NO_COLOR/FORCE_COLOR Node warnings.
These counts precede the subsequent corpus-revision refresh work.

## Actual selected media

The video workflow decodes the selected MP4 bytes and seeks to the synthetic occurrence offset of 7.5 seconds.
The audio workflow reads duration from the selected WAV and begins playback only after a real user click.
The fixture backend is visibly labeled synthetic and its fixtureMedia flag is off by default.
Browser delivery uses Vite loopback HTTP with range responses, not the native hefty-media protocol.
The occurrence offsets and poster are test inputs; this workflow does not generate or validate ASR or encrypted frame extraction.

The coordinator independently verified unchanged SHA-256 pins and stream durations with ffprobe.
audio-001.wav remains 280444 bytes with digest 2e28f2fe15df224a57ec45bcdb55a21af731b2ab7ca799c6d80b333029d9b32e and duration 8.761438 seconds.
clip-001.mp4 remains 697477 bytes with digest 3c8d688a9db70144313d013ce0f7500a92c891bbf77f9d150564130d03a0e973 and duration fourteen seconds.
The generated fixture manifest has a single durationSeconds field of fourteen; it must not be interpreted as the WAV's duration.
The coordinator did not hand-edit that generated manifest.

## Visual inspection

The coordinator inspected .local/ui-media-preview/04-decoded-frame-7.5s.png and 03-native-720x460-preview.png.
The decoded frame shows the expected blue-square scene and a 0:07 control position, with a browser buffering glyph still visible in that capture.
That screenshot is not evidence of settled playback latency or pixel parity.
The compact preview shows the caption and media controls inside the 720 by 460 browser viewport.
At this height the results strip is intentionally hidden while preview is open, and metadata can scroll inside the preview.
Position and step controls remain available; this is an explicit layout trade-off rather than an unobscured simultaneous results/preview claim.

## Acceptance boundary

Native media URLs and poster URLs have separate frontend validators, with encoded occurrence identifiers preserved.
Unit tests cover one-shot seeking, offset zero versus absent, invalid offsets, media errors, unsafe URL rejection, and stale source events.
The coordinator verifies this browser/UI slice, not a launched Tauri webview, native source routing, OS glass, keychain, Windows playback, or whole-app parity.
Required fresh Muse acceptance remains blocked by rate limits.
