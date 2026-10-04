# Speech model

The engine requires one ggml-format Whisper model for `whisper-cli`. This file
records the exact artifact that the measured transcript quality was taken with, so
a run can be reproduced or audited.

## Pinned model

| Field | Value |
| --- | --- |
| File | `ggml-base.en.bin` |
| Repository | `ggerganov/whisper.cpp` on Hugging Face |
| Source URL | `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin` |
| Size | 147 964 211 bytes |
| SHA-256 | `a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002` |
| Language | English (`ggml-base.en`) |

The digest is the LFS object id published by the repository, confirmed against the
`x-linked-etag` returned by the resolve endpoint. Both are values the source
publishes; neither was computed locally and presented as a checksum.

Model files are not committed. They live in the gitignored
`.local/media-extraction/models/` directory.

## Acquisition

```sh
aria2c -c -x16 -s16 --auto-file-renaming=false --allow-overwrite=false \
  --summary-interval=0 \
  -d <repo>/.local/media-extraction/models \
  -o ggml-base.en.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin

shasum -a 256 <repo>/.local/media-extraction/models/ggml-base.en.bin
```

Always pass `-o`. Hugging Face redirects would otherwise save the file under a
content-derived name. `-c` resumes a partial download and reuses a complete file.

## Verification is not optional

`MediaEngineConfig::with_asr_model_sha256` pins the digest. The engine recomputes
the digest over the bytes it is about to load on every run and refuses to
transcribe on a mismatch, returning `media/model_verification_failed`.

An empty or absent digest is not a verification. `asr_model_sha256` is
`Option<String>` precisely so that "I did not pin one" is distinguishable from "I
pinned the wrong one". Production callers must pin it.

## Model choice

`ggml-base.en.bin` is the smallest English-only model that still recognises the
fixture accurately, at 141 MiB. It is pinned deliberately: a larger model would be a
different experiment, not a fix for a defect.

The transcript it produced for the fixture, decoded for real from
`.local/media-fixture/audio-001.wav`:

```text
Invoice Arctic 4821. The total is $246.80. The delivery contains a blue office chair.
```

Measured raw word error rate against the fixture manifest ground truth: **0.5000**
(12 errors over 24 reference words).

That number is honest and needs its caveat. The recognizer normalizes speech to
digits and currency (`"four eight two one"` to `4821`, `"two hundred forty six
dollars and eighty cents"` to `$246.80`), and the reference spells the same content
out in words. Every error is a formatting difference of that kind. Under a
normalization that expands written digits back into spoken digits the same output
scores 0.2500. Both numbers are reported rather than only the flattering one.

This is a single fixture with a single sample. It is a regression guard, not a
benchmark, and it says nothing about accented speech, noise, or overlapping
speakers.

## Alternatives

Not downloaded and not measured here: `ggml-tiny.en.bin` (74 MiB, expected to be
materially worse on the invoice number) and `ggml-small.en.bin` (465 MiB). Upgrading
is justified only by a measured fixture that `base.en` actually fails.

## Licence

The model weights are distributed by the upstream `whisper.cpp` project. Consult
the repository for the authoritative licence terms before redistribution. This crate
downloads the weights; it neither vendors nor relicenses them.

No weights from any reference application are used, and no licensing is bypassed.