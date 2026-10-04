# Coordinator digest ABI preflight

Date: 2026-10-04.

The coordinator compiled a C11 signature and layout check against the installed CommonCrypto SDK header using xcrun clang with warnings treated as errors.
The source was supplied through stdin with -fsyntax-only, so no binary or external artifact was produced.
Result: exit zero.

The installed SDK confirms CC_SHA256_CTX size 104, alignment 4, and count/hash/wbuf offsets 0, 8, and 40.
CC_LONG is four bytes, and finalization takes the digest pointer before the context pointer.
Source inspection confirms the Rust context carries repr(C) and the declarations use the matching argument order.
This is an executed native-header check, not yet a compiled Rust layout test or independent FFI review.

## Unit-test portability gap

Coordinator source inspection found the tamper test falling back to deterministic bytes when the public tokenizer cache is absent, then comparing those bytes' digest to the real tokenizer pin.
That branch cannot demonstrate portable cache-independent integrity testing.
The neighboring known-answer test also returns early when the cache is absent, and its 56-byte example does not cross a 64-byte SHA-256 block despite its comment.
The 711649-byte tokenizer is smaller than the one-megabyte read buffer, so it does not exercise multiple streaming updates by itself.
These are source-level test-coverage findings assigned for a runnable empty-cache regression, not reported as executed fresh-checkout failures.

Space Bunny owns a narrow follow-up adding compiled Rust ABI assertions, cache-independent known-answer/tamper checks, and a multi-chunk digest comparison against the portable implementation.
Actual pinned-tokenizer verification remains a separate explicit representative test and must fail when its selected model is unavailable rather than masquerading as a cache-independent unit pass.
No further full-model timing sample or downloaded-model modification is authorized by this follow-up.

## Readiness caller trace

Coordinator graph inspection confirms that the backend InferenceBridge.status calls InferenceEngine.status.
EngineInner.status returns immediately when inference sessions are loaded, so that ready-state poll does not rehash model files.
When sessions are not loaded, it still calls verify_all against the model root before reporting disk verification.
Thus a claim that every backend poll hashes the full cache is incorrect, while the unloaded-but-complete-cache path still needs runtime latency validation.
No status behavior was changed during this trace.

## Native inspection gate

The coordinator reran the console-state preflight through ioreg.
Both CGSSessionScreenIsLocked and IOConsoleLocked still report Yes.
No native window inspection, native screenshot acceptance, or real keychain round trip was performed.
Desktop unlock and required independent Muse review remain external gates.
