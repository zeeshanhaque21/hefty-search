# Speech model

The engine requires one ggml-format Whisper model for `whisper-cli`. This file
records the exact artifact that the measured transcript quality was taken with, so
a run can be reproduced or audited.

## Pinned model

| Field | Value |
| --- | --- |
| Field | Value |
| --- | --- |
| File | `ggml-base.en.bin` |
| Repository | `ggerganov/whisper.cpp` on Hugging Face |
| Source URL | `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin` |
| Size | 147 964 211 bytes |
| SHA-256 | `a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002` |
| Language | English (`ggml-base.en`) |

### Provenance

The digest was obtained from the Hugging Face `paths-info` API, which returns the
LFS object id for the file, and it was observed to agree with the `x-linked-etag`
header on the `resolve` endpoint.

Both values come from the same upstream object served by the same host. They are
two fields describing one file, not two independent attestations, and they are not
two independent reviews. Their agreement is a consistency check that the fetch was
not truncated or redirected to a different object. It is not proof of integrity
against a compromised upstream.

The real integrity check is the last line of the acquisition block below: the
digest recomputed over the downloaded bytes matches the published value. That check
is local and repeatable, and `with_asr_model_sha256` enforces it on every run.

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

Two caveats, both load-bearing.

**The scorer is a heuristic, not ground truth.** The 0.5000 figure comes from a
hand-written normalization and a plain Levenshtein distance over word tokens, in
`tests/real_fixture.rs`. It is not a standard ASR evaluation harness and has not
been checked against published WER tooling. Inspecting the output, all 12 raw
errors look like digit and currency formatting: the recognizer writes `4821` where
the reference spells "four eight two one", and `$246.80` where the reference spells
"two hundred forty six dollars and eighty cents".

**The normalized 0.2500 is not explained away by formatting.** Under a
normalization that expands written digits back into spoken digits, the same output
scores 0.2500, meaning 6 errors remain after accounting for number formatting.
The claim that all 12 errors are cosmetic does not survive its own normalization.
Those residual 6 are not individually diagnosed. Treat both numbers as the output
of an unreviewed scorer on one sample, and treat the residual error as unresolved.

Do not describe this fixture as evidence that transcription quality is acceptable.
It is evidence that the recognizer finds the required phrases in this one clip,
with real timestamps, from real decoded audio.

### Timestamp scope

The transcript has one segment spanning `0.00s` to `8.72s`. That establishes segment
boundaries, not per-word timing. **Word-level timestamp accuracy is UNVERIFIED.**

This matters for the backend: a search hit on a spoken phrase currently carries only
segment granularity. Seeking the player to `segment.start_seconds` lands within the
right utterance, not at the phrase. Any UI or acceptance claim that a player seeks
to the matching *word* is unsupported until word-level timing is measured. Do not
treat the `0.00s` segment start as a per-phrase seek target.

This is a documentation correction, not a new defect in the crate. The crate reports
exactly what `whisper-cli` produced, and nothing in it claims word-level timing.

### Scope

One fixture, one sample, one language. This says nothing about accented speech,
noise, overlapping speakers, or any non-English content. `asr_language` is
configurable, but only English has been exercised.

## Alternatives

Not downloaded and not measured here: `ggml-tiny.en.bin` (74 MiB, expected to be
materially worse on the invoice number) and `ggml-small.en.bin` (465 MiB). Upgrading
is justified only by a measured fixture that `base.en` actually fails.

## Licence

The model weights are distributed by the upstream `whisper.cpp` project. Consult
the repository for the authoritative licence terms before redistribution. This crate
downloads the weights; it neither vendors nor relicenses them.

No weights from any reference application are used, and no licensing is bypassed.