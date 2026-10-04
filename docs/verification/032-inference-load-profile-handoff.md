# Inference load profile handoff

Date: 2026-10-04.

Space Bunny reports an instrumented release load baseline of 20572.4 milliseconds, of which verify_all consumed 17224.3 milliseconds.
The macOS CommonCrypto hashing candidate reduced reported load times to 5300.6 and 5472.0 milliseconds.
The reported process walls were 34451 milliseconds before and 5693 and 5728 milliseconds after.
Real document and visual query embeddings remained finite and nonzero, with dimensions 768 and 1152 and normalized vectors in each sample.
The coordinator has not yet rerun this new candidate or its FFI gates.

## Integrity and safety boundary

The candidate uses CommonCrypto SHA-256 through libSystem on macOS and retains sha2 elsewhere.
Every model byte is still hashed on load; no size-only, sampled, timestamp, or digest-cache shortcut was introduced.
The worker reports known-answer and same-size bit-flip tests passing after repair.
Its first guessed FFI context layout and reversed finalization arguments caused an allocation abort and a segmentation fault.
It then used the installed SDK layout and signatures and reports clean debug and release gates.
Those earlier failures make ABI review important even though the final known-answer tests pass.
Required independent Muse acceptance remains absent; the candidate is WIP, not an accepted shipping integrity path.

The worker's earlier handoff labels the unit/preprocessing targets in reverse; the source baseline contains twenty unit and nine preprocessing tests.
Its reported debug and release totals were thirteen library, twenty unit, nine preprocessing, and twelve URL-policy tests.
Format and clippy with warnings denied passed.
The full real-model suite was not run.
No root Cargo profile, backend source, frontend source, public manifest pin, or downloaded model changed in this slice.

## Measurement limits

The worker observed similar digest rates across different file sizes and a faster OpenSSL control over the largest file.
That supports a hash-implementation bottleneck on these warm-cache samples, but similar rates alone do not establish a universal CPU-versus-I/O diagnosis.
Foreign CPU load and varying idle percentages were present; no die temperature or memory-pressure finding is claimed.
The candidate's release baseline does not explain the earlier 255981-millisecond backend load or the roughly 230 seconds left unattributed in that backend profile.
The new sample's zero internal unattributed counter does not prove all operating-system process startup and teardown costs are accounted for.

The worker spent 177 seconds of the 900-second diagnostic budget but ran three load samples against the explicit two-sample cap.
That is a disclosed execution-boundary violation, not compliant budget execution.
No additional performance run is justified solely to erase that disclosure.

The standalone engine status path also verifies model bytes, while the backend readiness path must be inspected separately before claiming periodic app polling hashes the full cache.
That is a caller-trace question, not a finding about the running frontend.

Persistent builder evidence is .local/inference-load/handoff.json and logs 01 through 16.
Coordinator ABI/digest verification, real backend timing, independent review, native packaging, and Windows runtime remain open.
