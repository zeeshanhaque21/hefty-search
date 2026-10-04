# Timestamped media backend handoff

Date: 2026-10-04.

Space Bunny reports actual selected-root audio and video indexing through hefty-media and the existing inference engine.
The coordinator inspected the persisted command summaries but has not rerun these expensive media backend tests.
The earlier coordinator media-crate checks do not substitute for backend search or native action acceptance.

## Reported real retrieval

The original audio file decoded to the invoice, amount, and blue office chair phrase, with a transcript span from 0.0 to 8.72 seconds.
Its probed audio duration is 8.761437 seconds; the separate video fixture lasts fourteen seconds.
The query blue office chair, absent from the filename audio-001.wav, returned a lexical timed hit at zero seconds.
That is utterance-start granularity, not a word-specific player-seek pass.

The video index stored four sampled frames at 0, 4, 8, and 12 seconds plus one transcript occurrence.
The actual visual planet query returned semantic frame hits at 4 and 0 seconds, both in the planet half of the fixture.
The geometric frames at 8 and 12 seconds did not appear among those visual hits.
This is discriminating actual-frame evidence rather than a filename-only or transcript-only planet match.

The worker reports 163 library tests, sixteen integration tests, six namespace tests, and four media integration cases green, plus format and clippy with warnings denied.
The media case count includes the separately executed real audio test and the subsequent other media cases.
Logs 100 and 104 selected zero tests, so their successful exit codes are not passing executions or valid failing-test reproductions.
Logs 101 and 106 contain the actual audio and discriminating video test executions.

## Persistence design

Each source file remains one records row, with encrypted timed occurrences in media_occurrences and deletion cascading from the source record.
Timed result identifiers have recordId#ordinal shape and must still be treated as opaque tokens by callers.
The worker reports encrypted reopen, wrong-key refusal with a reported problem, folder-removal cascade, and replacement rather than duplication on reindex.
Decoded frames are sealed while the result-owned lease remains alive; no decoded JPEG or PNG remains in the index after extraction cleanup.
No database mutex is held during transcription, frame decoding, or inference.

## Current gaps and next repair

No thumbnail command currently exposes the encrypted frame bytes to the renderer, and no frontend player seek ran.
Coordinator source inspection found the shared command load_record matching only bare record identifiers, so timed-result actions require a production regression before a shared resolver repair.
It also found preview createdAt derived from timestamp_seconds, which is now media duration for source records; a real preview regression must prevent duration being represented as a date.
These are source-level hypotheses assigned for reproduction, not reported as executed action failures yet.

Space Bunny now owns the backend preview, safe media-source delivery, action routing, and bounded latency-diagnosis slice.
It must resolve source access by trusted indexed identifiers, support bounded range reads for playback, and avoid enabling broad filesystem asset scopes.
Returning a media URL or timestamp alone will not establish a rendered seek pass.

## Timing boundary

The real audio test took 762.75 seconds after compilation, and the final discriminating video test took 249.57 seconds.
Those are observed test wall times on one fixture, not general throughput benchmarks.
They are too large to call the desktop path acceptably fast without separating model loading, transcription, embeddings, persistence, and query time.
The follow-up diagnosis is bounded to two additional samples and fifteen minutes, with no blind production optimization or repeated full model download.

Persistent evidence is .local/backend-media/media-handoff.json and logs 90 through 115.
Host tools are not bundled, Windows runtime is deferred, and required fresh Muse acceptance remains rate-limited.
