# hefty-inference

Portable, offline, local inference for Hefty Search.
Crate package name is `hefty-inference` and the Rust module is `hefty_inference`.
The backend imports it as `hefty-inference = { path = "../crates/inference" }` and must adapt to the API below rather than change it.

## What it actually runs

Two separate embedding spaces, never mixed.

| Role | Model | Repo | Licence | Dim | Max tokens |
| --- | --- | --- | --- | --- | --- |
| Visual (image + visual query) | `google/siglip2-so400m-patch16-256` via the ONNX community export | `onnx-community/siglip2-so400m-patch16-256-ONNX` @ `7881d8f282cbd7cdeac1aca6bed493a36d58e713` | Apache-2.0 | 1152 | 64 |
| Document text | `Snowflake/snowflake-arctic-embed-m-v1.5` (official upstream ONNX) | `Snowflake/snowflake-arctic-embed-m-v1.5` @ `e58a8f756156a1293d763f17e3aae643474e9b8a` | Apache-2.0 | 768 | 512 |

Both upstream cards declare Apache-2.0.
This is the same model family the reference application names, but the weights are the public upstream weights downloaded from Hugging Face, not the reference application's bundled files, which are not redistributed here.
No proprietary or unlicensed export is used.
Execution is ONNX Runtime through the Rust `ort` crate on CPU, so the same code path works on macOS and Windows.
Hardware acceleration is not enabled in this slice.

`embed_visual_query` and `embed_image` return 1152-dim L2-normalised vectors that are directly comparable by cosine similarity.
`embed_text_query` and `embed_document` return 768-dim L2-normalised vectors in a different space that must never be mixed with the visual space.

## Public API

```rust
use std::path::{Path, PathBuf};
use hefty_inference::{InferenceEngine, InferenceError, ModelProgress, ModelStatus, prepare_models};

let engine = InferenceEngine::new(PathBuf::from("models"));
let status: ModelStatus = engine.status();          // ready, downloading, progress, message
engine.load()?;                                      // verifies digests, then loads sessions

let visual_of_image: Vec<f32> = engine.embed_image(Path::new("photo.png"))?;
let visual_of_text:  Vec<f32> = engine.embed_visual_query("a red bicycle")?;
let doc_of_text:     Vec<f32> = engine.embed_document("Invoice 2026-03 total 42 EUR")?;
let query_of_text:   Vec<f32> = engine.embed_text_query("invoice total")?;

prepare_models(Path::new("models"), |p: ModelProgress| {
    println!("{} / {} {}", p.downloaded_bytes, p.total_bytes, p.message);
})?;
```

Signatures, exactly as agreed in `docs/CONTRACTS.md`:

- `InferenceEngine::new(model_root: PathBuf) -> Self` constructs an unloaded engine.
- `fn status(&self) -> ModelStatus`
- `fn load(&mut self) -> Result<(), InferenceError>`
- `fn embed_visual_query(&mut self, text: &str) -> Result<Vec<f32>, InferenceError>`
- `fn embed_image(&mut self, path: &Path) -> Result<Vec<f32>, InferenceError>`
- `fn embed_text_query(&mut self, text: &str) -> Result<Vec<f32>, InferenceError>`
- `fn embed_document(&mut self, text: &str) -> Result<Vec<f32>, InferenceError>`
- `fn prepare_models(model_root: &Path, progress: impl FnMut(ModelProgress)) -> Result<(), InferenceError>`

Public types, all serde serialisable with camelCase field names:

- `ModelStatus { ready: bool, downloading: bool, progress: f32, message: String }`
- `ModelProgress { downloaded_bytes: u64, total_bytes: u64, message: String }`
- `InferenceError`, serialised as `{ "code": "...", "message": "..." }`

Model objects are constructed lazily and are bounded: the image decoder refuses images above a bounded pixel budget, tokens are truncated to the model's trained context, and each ONNX session is created once and reused.

## Semantics and honesty rules

- There is no lexical fallback. If a model is missing, corrupt, or incompatible, every embed call returns a typed `InferenceError` with an actionable message instead of degrading to keyword matching.
- `load()` re-verifies the SHA-256 of every cached file, including previously downloaded ones, so a truncated or tampered cache is an error and not a silent quality loss.
- A failed digest never leaves a partial file in place: downloads stream into a `.part` file, are resumable with a `Range` request, and are renamed into place only after the digest passes.
- `status().message` always names the actual model and the actual problem.

## Model manifest

`models/manifest.json` is checked into this crate and holds the pinned file list with real published SHA-256 digests taken from the Hugging Face LFS object ids, plus licences, preprocessing parameters, embedding dimensions, and context lengths.
Changing a digest is a deliberate act and requires re-verifying the file against upstream.

Pinned set, 5,014,879,408 bytes total:

| File | Bytes | SHA-256 (published) |
| --- | --- | --- |
| `siglip2-so400m-patch16-256/vision_model.onnx` | 1712134973 | `2415065fbb48adfbc675ce65d8ed8eec057a8317fcdb2144032e84f645e59709` |
| `siglip2-so400m-patch16-256/text_model.onnx` | 599026 | `1be6a35f94aa0d1aa15024569ccb7637c7157809624922e50e22d746d43745a5` |
| `siglip2-so400m-patch16-256/text_model.onnx_data` | 2831131584 | `63d8d7143941701e6582bcbdb2385bcad49e825c58aafa0e28dcf828c6121e53` |
| `siglip2-so400m-patch16-256/tokenizer.json` | 34363039 | `cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322` |
| `snowflake-arctic-embed-m-v1.5/model.onnx` | 435939137 | `bc6f7662487a0796e6f86229c8e5c3ab2f7059e08e0bb2f524125273f72171c4` |
| `snowflake-arctic-embed-m-v1.5/tokenizer.json` | 711649 | `91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854` |

Files are stored under the model root in a fixed layout:

```
<model_root>/siglip2-so400m-patch16-256/{vision_model.onnx, text_model.onnx, text_model.onnx_data, tokenizer.json}
<model_root>/snowflake-arctic-embed-m-v1.5/{model.onnx, tokenizer.json}
```

`text_model.onnx_data` is ONNX external data for the SigLIP text tower and must sit next to `text_model.onnx` under exactly that name or the session fails to load.

### Preprocessing, and why it is pinned exactly

The parameters come from each model's own config, not from guesswork:

- Images: 256x256, Pillow `BILINEAR` (the upstream `preprocessor_config.json` pins `"resample": 2`, which is Pillow's `BILINEAR`, not bicubic), `rescaleFactor` 1/255, per-channel mean and std 0.5, layout `[1, 3, 256, 256]` float32.
- SigLIP text: lowercased, no special tokens added, truncated to the tower's 64 learned position embeddings.
- Arctic text: queries get the upstream prefix `Represent this sentence for searching relevant passages: `, documents do not, truncated to 512.

Verified against the upstream Python stack (`transformers` 5.12.1 plus `onnxruntime` 1.27.0) on this machine, comparing normalised embeddings:

- image tensor: cosine 0.999995 against the Pillow BILINEAR reference.
- SigLIP text: cosine 1.000000 against the `add_special_tokens=False`, unpadded reference.
- Arctic sentence embedding: cosine 1.000000 against the `onnxruntime` reference for the same input.

An earlier bicubic resize scored 0.982 against the bilinear reference, which is why the manifest now pins `bilinear` and an unrecognised filter name is a typed error rather than a silent default.

## Commands

Run from the repository root. There is no workspace manifest, so every command names this crate's manifest and keeps its own target directory.

```bash
# Offline unit tests only (no models required)
CARGO_TARGET_DIR=.local/inference/target cargo test --manifest-path crates/inference/Cargo.toml --lib --test unit --test preprocess

# Lint
CARGO_TARGET_DIR=.local/inference/target cargo clippy --manifest-path crates/inference/Cargo.toml --all-targets -- -D warnings

# Download every pinned file with digest verification and progress reporting
CARGO_TARGET_DIR=.local/inference/target cargo run --release --manifest-path crates/inference/Cargo.toml --example prepare_models -- models

# Real end-to-end smoke: downloads if needed, then embeds a generated fixture image and text
CARGO_TARGET_DIR=.local/inference/target cargo run --release --manifest-path crates/inference/Cargo.toml --example smoke -- models

# Both helpers above, plus the real-inference tests, in one shot
crates/inference/scripts/prepare.sh
crates/inference/scripts/check.sh --real
```

The helper scripts live under `crates/inference/scripts/` rather than `scripts/models/` because the repository `.gitignore` has a `models/` rule that would ignore that path.
Moving them needs a coordinator-owned `.gitignore` change, which this lane did not make.

The `smoke` example generates its own small fixture image and document under `.local/inference/fixtures`, so it never reads personal files.
It prints embedding dimensions, L2 norms, and the cosine ranking of several queries, and it reports what it measured and nothing else: no recall, latency, or quality claim is made beyond those printed numbers.

## Tests

- `tests/unit.rs`, 20 offline tests: manifest parsing and digest pinning, manifest tamper rejection (empty digest, escaping path, missing licence, missing preprocessing), camelCase serialisation, error-code wire stability, L2 normalisation, cosine geometry, empty input, unloaded engine, and a right-sized stub file still failing its digest.
- `tests/preprocess.rs`, 9 offline tests over real generated PNG and JPEG files: NCHW shape, value range, mid-gray mapping to near zero, non-square resize, oversized rejection, junk-file rejection, directory rejection.
- `tests/real_models.rs`, 7 tests against the real 5 GB download: repeated digest verification of the cache, one-byte and truncated corruption both caught as `checksumMismatch`, visual and text separation on generated fixtures, query-prefix effect, missing-model typed errors, and deterministic repeat inference. Each test prints its measured numbers. They skip with an explicit message, never a silent pass, when the model root is absent.

Measured on an Apple M3 Max, `ort` 2.0.0-rc.13, CPU execution provider, four intra-op threads, release build: `load` of the full 5 GB set about 20 s, image embed about 0.8 to 1.3 s, visual text query about 0.3 to 0.4 s, document embed about 0.1 s, text query about 0.02 s. These are single-run numbers on this machine, not a benchmark.

## Licences

Apache-2.0 model weights from Hugging Face: `google/siglip2-so400m-patch16-256` and `Snowflake/snowflake-arctic-embed-m-v1.5`.
MIT or Apache-2.0 Rust dependencies, per each crate's own licence.
No model weights are committed to this repository.
This crate covers visual and document-text encoding only.
Audio, video, people recognition, and VLM query handling are a later slice and are deliberately absent rather than stubbed.
