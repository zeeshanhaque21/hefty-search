# hefty-media

Bounded local audio and video extraction for Hefty Search.

This crate turns a media file into the two things a search index needs: a spoken
transcript with real time positions, and frames sampled at real presentation times.
Both come from decoding the actual bytes with local tools. No hosted API is called,
and no transcript is ever synthesised from metadata or from a fixture manifest.

## Scope of this slice

This crate is the provider-runnable extraction engine. Wiring it into the Tauri
backend search and seek path is the next slice and is not included here. The seam
is [`MediaEngine`], which needs no backend knowledge to call.

## Requirements

External programs, resolved on PATH unless a path is set in configuration:

| Tool | Used for |
| --- | --- |
| `ffprobe` | Container and stream metadata |
| `ffmpeg` | Bounded 16 kHz mono decode, bounded single-frame extraction |
| `whisper-cli` | Local speech recognition |

A ggml-format Whisper model is also required. See `MODELS.md` for the pinned
source, digest, and licence.

## Usage

```rust
use std::path::Path;
use hefty_media::{CancellationToken, FrameFormat, MediaEngine, MediaEngineConfig};

let config = MediaEngineConfig::new("/var/tmp/hefty-media", "/models/ggml-base.en.bin")
    .with_asr_model_sha256("a03779c8...")
    .with_frame_sampling(2.0, FrameFormat::Jpeg)
    // Required for any caller that embeds the frame bytes.
    .with_frame_output_dir("/var/lib/hefty/frames");

let engine = MediaEngine::new(config);
let cancel = CancellationToken::new();

let audio = engine.extract_audio(Path::new("/media/narration.wav"), &cancel)?;
for segment in &audio.segments {
    println!("{:.2}-{:.2} {}", segment.start_seconds, segment.end_seconds, segment.text);
}
# Ok::<(), hefty_media::MediaError>(())
```

### Frame output directory

See "Frame lifetime" below. The short version: the default keeps frames readable
for as long as the result is alive, and `with_frame_output_dir` moves them to a
directory you own.

## Commands

```text
# Full check
cargo fmt --manifest-path crates/media/Cargo.toml --check
cargo clippy --manifest-path crates/media/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/media/Cargo.toml

# Runnable extraction over a real file
cargo run --release --manifest-path crates/media/Cargo.toml --example extract -- \
    --model <ggml-model> <media-path>

# Real-fixture acceptance, including measured transcript quality
cargo test --manifest-path crates/media/Cargo.toml --test real_fixture -- --nocapture
```

`tests/real_fixture.rs` skips itself, loudly, when the fixture, the tools, or the
model are absent. A skip is never reported as a pass.

## Safety properties

These are enforced by tests, not by convention.

- **No shell.** Every tool is spawned directly with an argument vector, so a
  filename containing `;` or `&&` is an ordinary filename.
- **Bounded capture.** Stdout and stderr are drained into fixed-size buffers. A
  tool that floods output cannot exhaust memory, and draining continues past the
  limit so the child never blocks on a full pipe.
- **Bounded work before allocation.** Input size, probed duration, planned frame
  count, decoded PCM size, frame size, segment count, and transcript size are all
  checked. The cheap checks run before any decode begins.
- **Cancellation and timeouts.** Each step observes a [`CancellationToken`]. On
  cancellation or a budget overrun only the child this crate spawned is signalled;
  no process group is touched.
- **No partial results.** If any stage fails the whole extraction fails, and the
  scratch directory is removed. A failed tool never yields partial output.
- **Owned frame cleanup.** Engine-created frame directories carry an ownership
  marker and are removed only when that marker verifies. A path that fails the check
  is left alone rather than deleted on a guess. A caller-owned durable directory is
  never leased and never removed by this crate.
- **Typed unavailability.** A missing tool or model is a typed
  [`MediaError`], never a silently empty transcript.
- **Path scrubbing.** Error text and serialized results expose file names only, so
  media under a personal directory cannot leak its layout to logs or the UI.
- **Digest-verified inputs.** Source and model are proven by SHA-256, so results
  are reproducible and a mutated input cannot be silently accepted.

## Error codes

`MediaError::code()` returns a stable string for the UI remediation table:

`media/tool_not_found`, `media/tool_failed`, `media/timed_out`, `media/cancelled`,
`media/model_missing`, `media/model_verification_failed`, `media/limit_exceeded`,
`media/invalid_output`, `media/io`.

## Windows

Architecturally portable: paths go through `std::path`, tool invocation uses
argument vectors, and no Unix-only API is used in the library. **Runtime support is
unverified.** The three external programs must be present and on PATH, which on
Windows means either a PATH entry or explicit paths via
`MediaEngineConfig::with_tool_paths`. Bundling those binaries is deferred work and
is not claimed here.

## Frame lifetime

`extract_video` always returns frames the caller can actually read. Where the bytes
live depends on configuration:

**Default, no `with_frame_output_dir`.** The engine creates a directory named
`frames-<pid>-<counter>` under the configured scratch root, writes frames there, and
hands the lease to the returned [`VideoExtraction`]. Frames stay readable for as long
as the result is alive and are removed when the last clone drops. The lease is shared
by every clone, so holding a clone keeps the files on disk.

```rust
let result = engine.extract_video(path, &cancel)?;
for frame in &result.frames {
    let bytes = std::fs::read(&frame.path)?;   // works: result still alive
    embed(&bytes);
}
drop(result);                                  // directory removed here
```

**With `with_frame_output_dir(dir)`.** Frames are written to `dir`, which this crate
never removes and never leases. That directory belongs to the caller, who owns its
cleanup. Use it for a backend-managed cache, not for arbitrary untrusted paths.

Cleanup removes only a directory the lease provably created: it holds an ownership
marker and refuses to delete anything whose marker is missing or foreign. A
caller-owned directory is never a lease, so no drop path can remove it. Consecutive
runs get separate directories and cannot overwrite each other.

## Timestamp precision

Frame timestamps are snapped to the frame grid: `floor(t * fps) / fps`, using the
container's average frame rate. On constant-frame-rate sources that is a real
presentation time. On variable-frame-rate sources the container average is only an
approximation, and **VFR frame-accurate timing is unverified**; the tested fixture is
constant frame rate. Exact VFR timing would need per-frame timestamps read from the
container, which this crate does not do.

Transcript segments carry span boundaries only. **Word-level timestamp accuracy is
unverified.** A segment start places a player within the right utterance, not at a
particular phrase.

## Known gaps

- Search integration, and seeking the UI player to a returned timestamp, belong to
  the backend slice. A segment start is utterance granularity, not word granularity.
- Frame embedding is the caller's job. This crate returns frame paths; the existing
  `hefty-inference` engine consumes them directly.
- The measured transcript quality in `tests/real_fixture.rs` is one fixture, one
  sample, scored by a hand-written heuristic. It is a regression guard, not a
  benchmark. See `MODELS.md`.
- Variable-frame-rate frame timing is approximate; only constant frame rate is proven.