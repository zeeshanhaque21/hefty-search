# Shared implementation contracts

The coordinator owns this contract.
Builders must report proposed changes before altering another lane's interfaces.

## File ownership

- UI builder: src/**, index.html, tests/ui/**, public/** excluding copied reference assets, package.json, pnpm-lock.yaml, tsconfig*.json, vite.config.ts, and eslint.config.js.
- Backend builder: src-tauri/**, backend integration tests, excluding root frontend manifests.
- Inference builder: crates/inference/** and model-setup tooling under scripts/models/**.
- Coordinator: root manifests/configuration, docs/**, scripts/verification/**, GitHub tracking, integration, commits.

## Tauri commands

Use snake_case command names and camelCase JSON fields.
Every result must be serializable and every failure must have a user-actionable message.

- get_state: folders, indexing status/progress/errors, model readiness, settings.
- add_folders: paths selected by the native picker; returns updated state.
- remove_folder: folder id; removes only index records, never originals.
- search: query plus optional kind/sort/folder filters; returns grouped-compatible results and semantic readiness.
- pause_indexing and resume_indexing: return updated state.
- get_preview: result id; returns metadata and bounded preview content or authorized local URL.
- open_file, reveal_file, copy_path, rename_file: result id, with new name only for rename.
- image_search: explicitly selected image or captured screenshot; same result contract.
- get_model_status and prepare_models: model readiness/progress, no silent fallback.
- update_settings: indexing mode, theme, reduced motion, Backpack and opt-in people controls.

## Search result

Each result contains id, path, name, kind, score, matchType, snippet, optional thumbnailUrl, and optional timestampSeconds.
Kinds are photo, video, audio, and document.
SearchResponse contains query, results, total, semanticReady, and warnings.
Scores are ranking values, not calibrated probabilities.
The backend must not accept arbitrary source paths for result actions; resolve the result id against indexed records.

## Frontend state

AppState contains folders, indexing, models, settings, and errors.
Folder summaries contain id, path, fileCount, and status.
Indexing contains status, processed, total, currentFile, elapsedSeconds, filesPerSecond, and errors.
Model status contains ready, downloading, progress, and an actionable message.
The UI must handle unavailable or evolving backend state without pretending it is a completed search.

## Inference Rust API

The crate package is hefty-inference and its Rust module is hefty_inference.
InferenceEngine::new(model_root: PathBuf) constructs an unloaded engine.
status(&self) returns ModelStatus with ready, downloading, progress, and message fields using camelCase serialization.
load(&mut self) returns Result<(), InferenceError>.
embed_visual_query(&mut self, text: &str), embed_image(&mut self, path: &Path), embed_text_query(&mut self, text: &str), and embed_document(&mut self, text: &str) return Result<Vec<f32>, InferenceError>.
prepare_models(model_root: &Path, progress: impl FnMut(ModelProgress)) returns Result<(), InferenceError> and verifies every required download.
ModelProgress has downloaded_bytes, total_bytes, and message fields.
The backend builder must adapt to those signatures rather than edit the inference crate.
Model download must use pinned manifest digests and remain separate from ordinary search execution.
