# RFC 001: portable local desktop search

Status: implementation baseline, subject to measured validation.

## Architecture

Use Tauri 2 for native windowing and desktop integration, a shared TypeScript frontend, and a Rust application backend.
Use separate visual and text embedding spaces with lexical retrieval and calibrated fusion, not one model for every modality.
Use SQLite for file metadata and durable indexing state.
Select the vector implementation after a representative measured smoke test.
Wrap platform integration behind explicit boundaries for shortcuts, previews, secrets, OCR, and media decoding.

## Inference boundary

An inference crate owns portable model execution, tokenization, image preprocessing, and model verification.
The app uses public upstream model distributions with a pinned manifest and licence notices.
Hefty's bundled weights are inspected only as evidence and are not redistributed.
Missing models must be surfaced explicitly.
Lexical results may remain available, but they must never be presented as proof that semantic retrieval works.

## Storage and file safety

Access is limited to explicitly selected files and folders.
Canonicalized paths and symlink handling must prevent escaping selected roots.
External links, cloud placeholders, malformed archives, oversized files, and unsafe filenames require bounded handling.
Intentional rename and drag-out are permitted; no automatic source-file mutations are permitted.
Authenticate encrypted index data and expose corruption as an actionable error, not silently empty search results.
Use OS-protected key storage and do not embed a static encryption key.

## Reference evidence

The reference uses SwiftUI and AppKit, CoreML visual/text encoders, Vision, AVFoundation, SQLite/GRDB, and local GGUF models.
Metadata identifies google/siglip2-so400m-patch16-256 and Snowflake/snowflake-arctic-embed-m-v1.5.
The upstream cards for these encoders declare Apache-2.0.
LiquidAI/LFM2.5-1.2B-Instruct uses a custom LFM licence, not Apache-2.0.
Library symbols do not prove shipped TTS or diarization features.
AuraFace's upstream card declares Apache-2.0, but the installed conversion's provenance is not yet verified.

## Visual contract

Target a frosted floating search bar, horizontal media rows, filter chips, a Backpack shelf, native-feeling previews, and compact settings/indexing surfaces.
Static literals identify Option+Space, Escape, and Command+Comma on macOS.
Native behavior and exact visual measurements require live reference capture.
Cross-platform code must not depend on AppKit outside macOS-specific adapters.
