# Initial real inference handoff

Date: 2026-10-04.

## Builder-reported results, pending independent verification

Space Bunny reports a working hefty-inference crate implementing the agreed visual/text inference and model-preparation API.
It reports 33 unit/preprocessing tests, seven real-model tests, a release smoke example, and clippy with warnings denied.
Reported model files total 5,014,879,408 bytes in the ignored project-root models/ directory.
The files are public pinned SigLIP2 visual and Arctic Embed document models, not proprietary reference-app model assets.

| Space | Reported model | Dimension |
| --- | --- | --- |
| Visual | google/siglip2-so400m-patch16-256 via ONNX Community | 1152 |
| Document text | Snowflake/snowflake-arctic-embed-m-v1.5 upstream ONNX | 768 |

The builder reports verifying all six model-file digests against published Hugging Face LFS identifiers.
It reports Rust/Python comparison cosine values of 1.000000 for both text pipelines and 0.999995 for images after correcting the resize filter to bilinear.
It also reports resume, corrupt-cache replacement, flipped-byte/truncated-file rejection, explicit unloaded/missing-model errors, and rehashing on load.
Those measurements are not represented as coordinator-executed or independent-review results.
The reported CPU timing measurements are single-run observations, not a benchmark or delivery SLA.

## Required next evidence

A fresh Muse reviewer must inspect actual preprocessing, tokenization, pinned manifests, model-file hashes, failure handling, and real output.
It must exercise a representative real inference query before any expensive repeat/integrity suite.
The neutral-filename NASA photo and geometric distractors provide a visual query check with a lexical-only baseline.
Crate-level embedding success does not prove desktop indexing, model persistence, native search fusion, or offline app behavior.

## Helper path correction

The builder placed model helpers under crates/inference/scripts/ because the generic models/ ignore rule also ignored scripts/models/.
The coordinator added a narrow scripts/models/ exception without exposing ONNX weights to Git.
An executed git check-ignore check confirmed scripts/models/prepare.py is not ignored, while models/vision_model.onnx and scripts/models/weights.onnx remain ignored.
The existing helpers have not been moved or revalidated at another path.
