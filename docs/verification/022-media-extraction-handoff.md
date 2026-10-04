# Real media extraction handoff

Date: 2026-10-04.

Space Bunny built the standalone hefty-media crate and reports 67 unit tests, seven real-fixture tests, and one documentation test passing, plus format and clippy with warnings denied.
The coordinator has not rerun that media suite or given independent acceptance.
The required fresh Muse media critic failed with the same rate-limit error, with no verdict or reset time.

## Reported real outputs

The local recognizer decoded the original fixture as "Invoice Arctic 4821. The total is $246.80. The delivery contains a blue office chair."
Its segment spans 0.00 to 8.72 seconds within the fourteen-second media fixture.
Raw word error rate was 0.5000, and the builder's number-normalized scoring was 0.2500, both on one sample.
These are regression observations, not a general transcription-quality benchmark.
Finite segment bounds do not establish word-specific seek accuracy for a phrase near the end of that segment.

The builder reports that the planet query scored the two-second frame 0.1342 and the eight-second frame -0.0425.
The geometric query scored those frames 0.0149 and 0.1978 respectively.
It visually inspected both frames and confirmed unchanged fixture hashes.
The current timestamp-grid evidence is from a constant-frame-rate fixture, not variable-frame-rate coverage.

ASR model: ggml-base.en.bin, 147964211 bytes.
Pinned SHA-256: a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002.
The digest was published as an LFS object identifier and resolve-endpoint linked ETag for the same upstream object; these are not independent trust sources.
The local download matched that published digest.
No hosted API or fixture-transcript substitution supplied the recognition output.

## Open API repair and integration

The builder identified that frames in default extraction scratch storage could be removed before the caller consumed returned paths.
An explicit durable output configuration was added, but the default success-path lifetime still requires reproduction and repair.
The same builder is now ensuring frame ownership or an explicit pre-processing error rather than documenting dangling successful output.
It must preserve cleanup of owned temporary content and avoid indefinitely persisting private decoded frames.

Backend indexing/search fusion, player seek, shipped ffmpeg/ffprobe/whisper runtime support, and Windows execution remain unfinished.
Existing binaries are host-installed; passing extraction tests does not prove a packaged app can use them.
Persistent baseline evidence is .local/media-extraction/handoff.json.
