# Browser media preview evidence

Screenshots written by `tests/ui/e2e/media-preview.spec.ts` on each run of the browser suite.
They are generated artifacts, never hand-edited, and they are regenerated rather than patched.

## What these are

Real browser captures of the panel previewing two explicitly selected project-local media fixtures.
The source files live under ignored .local directories and do not ship in a fresh checkout.

The panel itself is running on synthetic fixture metadata.
The banner at the top of every screenshot says so, and it is not decoration: the file names, sizes, dates and snippets in the preview are invented, and no index, no folder and no library is involved.

The media bytes are real.
The browser decoded the actual bytes of `.local/media-fixture/clip-001.mp4` and `.local/media-fixture/audio-001.wav`, served by the project's own dev server over loopback HTTP.

Nothing here is model output.
No embedding, no vector, no score, no semantic match and no transcript is computed, downloaded or inferred anywhere in this evidence.
The fixture result carries a hardcoded score, which is why the metadata is labelled synthetic.

## Files

`video-occurrence.png`
The full desktop panel at 1440x900 with the clip open at the hit's own offset.
The native control bar reads `0:07`, which is the position the occurrence carries, and the caption under the video reads `Frame at 0:07`.
The frame is a blue square on white, which is what the file really contains at 7.5 seconds.

`decoded-frame.png`
The same frame cropped to the video element, so a reviewer can see the decoded pixels without reading the surrounding UI.

`audio-user-playback.png`
The audio result after a real click on the element's own play control.
The control bar shows the pause glyph and `0:00 / 0:08`.
The click is a genuine user gesture, not a programmatic `play()` call.

`compact-720x460.png`
The same clip in a 720x460 browser viewport, the size the desktop window is configured to.
The results strip is deliberately not rendered at this height, because a 14px sliver of thumbnails is not a usable result.
The position indicator and the step buttons still move through results.

## How the captures are made settled

An earlier set of screenshots carried a buffering arc across the middle of the frame.
That was real and it was diagnosed rather than edited away: the element reported `readyState 4`, `seeking false` and `currentTime 7.50` within milliseconds of the seek, and the screenshot taken then still showed the glyph.
In this measured Chromium run, the inspected element fields did not distinguish that moment from the settled one.
requestVideoFrameCallback did not fire for this paused video, and getVideoPlaybackQuality returned no useful fields in this run.

So the capture waits for two things.
First the element state at the target offset, then the painted surface itself to stop changing: two consecutive screenshots compared byte for byte, with a bounded timeout that fails loudly rather than passing hollow.

Nothing is hidden to achieve a clean image.
The native controls stay, no CSS is injected, nothing is cropped to hide a region, and the poster is never overlaid on a decoded frame.
The audio capture deliberately does not use the stability gate, because playing audio never settles; its evidence is the transport state and the advancing clock.

## What these do not prove

No native playback.
No desktop window is rendered here.
The native console is locked, so there is no evidence of OS vibrancy, a transparent window, or any native chrome.
The 720x460 capture is a browser viewport, not the native window.

No protocol.
The `hefty-media` custom scheme, its Rust handler, range serving, the CSP and the IPC bridge are not exercised.
These files were served by the dev server's own loopback HTTP because a browser cannot run the Rust protocol.

No transcription and no new media quality.
No ASR ran.
The poster JPEG was produced by ffmpeg from the clip in an earlier slice and stands in for a sealed backend frame; it is not produced by the Rust backend and is not evidence that the backend seals frames.

No pixel parity.
There is no reference capture for this media and no claim of one.
The panel background is a flat wash and the result thumbnails are procedural SVG, so neither can be compared to anything.

No Windows.
Playback was verified in Chromium on one machine only.

## Source pins

The two files were unchanged by this work, verified by SHA-256 after every run.

`.local/media-fixture/clip-001.mp4`
`3c8d688a9db70144313d013ce0f7500a92c891bbf77f9d150564130d03a0e973`

`.local/media-fixture/audio-001.wav`
`2e28f2fe15df224a57ec45bcdb55a21af731b2ab7ca799c6d80b333029d9b32e`

## Privacy

Every visible string is artificial.
File names, folder paths, sizes and dates come from the synthetic fixture set.
No real home directory, no real personal path, no key, no token and no remote URL appears in any capture.
The paths that are shown are the invented `/fixtures/...` tree.

## Reproducing

Supply the two explicitly selected source files at the paths above and the existing poster fixture at .local/ui-media-preview/frame-7.5s.jpg before running the media suite.
Check the source pins rather than substituting other bytes and retaining these evidence claims.
Without those selected inputs, a fresh checkout cannot claim the real-media workflow passed.
With those prerequisites, `rtk proxy pnpm test:e2e` regenerates all four files.
`ffprobe` on the two source files reports the durations the tests assert: 14.000000 seconds for the clip and 8.761438 for the audio.
