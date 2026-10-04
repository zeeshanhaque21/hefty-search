# Digest streaming and ABI handoff

Date: 2026-10-04.

Space Bunny reproduced the missing-cache tamper-test failure with an empty project-local model root and without modifying the public cache.
The old synthetic digest e24bc62381f1224fbbb74688663f8f9743b9680b193edd666835e97b06e730eb was incorrectly compared to the public tokenizer pin and failed with exit 101.
The repaired ordinary digest tests use portable sha2 over the actual synthetic bytes as their reference, never a real model's digest for synthetic input.

The worker reports compiled size, alignment, and field-offset assertions matching the coordinator's installed SDK checks.
Deliberately changed layout assertions failed compilation and were reverted without invoking unsafe code.
New comparisons cover 64/65-byte boundaries, one-megabyte read boundaries, and two full read chunks plus a nineteen-byte tail.
A same-size final-byte flip changes the digest, and missing-file/directory access returns typed I/O errors.
The real pinned-tokenizer digest case is a separate explicit ignored test and passed against actual 711649-byte cached input.

The worker reports sixteen library tests, twenty unit tests, nine preprocessing tests, and twelve URL-policy tests passing, with five explicitly ignored cases in the library run.
Format, clippy with warnings denied, and library check passed in that handoff.
The coordinator has not yet independently rerun these new Rust cases.

## Remaining default-gate defect

The existing profile_one_pinned_tokenizer_through_the_production_verify_seam is still an ordinary test in the profiling module.
It verifies the whole text-model spec, not just the tokenizer, and therefore requires real selected model files.
The worker reproduced its empty-root failure with ModelsMissing for model.onnx and exit 101.
Consequently its simultaneous claim that all sixteen ordinary library tests pass without a model cache is not accepted.
The reported successful full suite used available real cache input for this profile case.

The worker now has an explicit narrow grant to mark that model-dependent profile test as opt-in, preserve its missing-model failure when selected, and verify the ordinary suite against an empty profile root.
No model-cache deletion, additional full-model timing run, or public-pin relaxation is authorized.
Later corrected counts must supersede the pre-isolation count above.

Windows target checking was blocked by the missing x86_64-pc-windows-msvc standard library.
A locally exercised portable sha2 branch does not establish Windows compilation or runtime acceptance.
Required independent Muse FFI review remains absent.
Persistent evidence is .local/inference-abi/handoff.json and logs 01 through 10; the follow-up will use cache-gate-handoff.json.
