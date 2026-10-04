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

Files are stored under the model root in a fixed layout:

```
<model_root>/siglip2-so400m-patch16-256/{vision_model.onnx, text_model.onnx, text_model.onnx_data, tokenizer.json}
<model_root>/snowflake-arctic-embed-m-v1.5/{model.onnx, tokenizer.json}
```

`text_model.onnx_data` is ONNX external data for the SigLIP text tower and must sit next to `text_model.onnx` under exactly that name or the session fails to load.

## Commands

```bash
# Unit and offline tests only (no models required)
CARGO_TARGET_DIR=.local/inference/target cargo test --manifest-path crates/inference/Cargo.toml

# Lint
CARGO_TARGET_DIR=.local/inference/target cargo clippy --manifest-path crates/inference/Cargo.toml --all-targets -- -D warnings

# Download every pinned file with digest verification and progress reporting
CARGO_TARGET_DIR=.local/inference/target cargo run --manifest-path crates/inference/Cargo.toml --example prepare_models -- models

# Real end-to-end smoke: downloads if needed, then embeds a generated fixture image and text
CARGO_TARGET_DIR=.local/inference/target cargo run --release --manifest-path crates/inference/Cargo.toml --example smoke
```

The `smoke` example generates its own small fixture image and document in `.local/inference/fixtures`, so it never reads personal files.
It prints embedding dimensions, L2 norms, and a cosine similarity between a visual query and the fixture image.
It reports what it measured and nothing else: no recall, latency, or quality claim is made beyond those printed numbers.

## Tests

- Offline unit tests cover manifest parsing and digest pinning, L2 normalisation, cosine similarity, token truncation, image preprocessing shape and value range, error mapping, and missing/corrupt state handling.
- `tests/real_models.rs` exercises real inference against the real downloaded models and is skipped, with an explicit message, when the model root is absent. It asserts dimension, norm, dtype mapping, and that a matching visual query scores above an unrelated one on a generated fixture. It never fakes vectors.

## Licences

Apache-2.0 model weights from Hugging Face.
MIT or Apache-2.0 Rust dependencies, per each crate's own licence.
No model weights are committed to this repository.
