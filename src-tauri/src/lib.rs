//! Hefty Search backend.
//!
//! Storage privacy posture: the only plaintext columns are numeric kind, state,
//! size and mtime. Paths, extracted text and vectors are sealed with
//! XChaCha20-Poly1305 under a key held in the OS key store, and the lexical
//! index is rebuilt in memory on open, so no plaintext full-text table exists
//! at rest. Decryption failure quarantines a row and surfaces an actionable
//! error instead of scoring it as empty.

pub mod actions;
pub mod commands;
pub mod crypto;
pub mod error;
pub mod extract;
pub mod indexer;
pub mod inference_bridge;
pub mod media;
pub mod model;
pub mod paths;
pub mod search;
pub mod state;
pub mod store;
pub mod window;

use error::{ErrorKind, HeftyError, Result};
use state::AppState;
use tauri::Manager;

/// The approved, unique application identifier.
///
/// Single source of truth for this app's on-disk and OS-level identity. It must
/// match `identifier` in `tauri.conf.json`, which Tauri uses for the bundle id,
/// the macOS application identity, and the preferences domain; the drift test in
/// `tests/namespace.rs` asserts the two cannot diverge.
///
/// It deliberately does NOT reuse the reference application's identifier or data
/// namespace: sharing either would let this app read, overwrite, or decrypt an
/// index it does not own.
pub const APP_IDENTIFIER: &str = "com.zeeshanhaque.heftysearch";

/// Where the index and models live.
///
/// Kept under the app data directory rather than beside the executable, so a
/// read-only install location is not required. The directory is named after
/// `APP_IDENTIFIER` so this app can never collide with, or read, another
/// application's data directory.
pub fn default_index_dir() -> std::path::PathBuf {
    let base = dirs_next::data_dir().unwrap_or_else(std::env::temp_dir);
    base.join(APP_IDENTIFIER)
}

pub fn default_model_root() -> std::path::PathBuf {
    default_index_dir().join("models")
}

/// Build and run the desktop application.
pub fn run() {
    let index_dir = std::env::var_os("HEFTY_INDEX_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_index_dir);
    let model_root = std::env::var_os("HEFTY_MODEL_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_model_root);

    // Opened before the builder so the media protocol handler can hold its own
    // `Arc<Store>`. Tauri state is only borrowable from the event loop, and the
    // handler does blocking file IO on a bounded worker, so it must not borrow
    // across that boundary.
    let backend = AppState::open(index_dir, model_root)
        .unwrap_or_else(|e| panic!("failed to open the index: {}", describe_error(&e)));
    let media_store = backend.store.clone();

    tauri::Builder::default()
        // Native folder picker. The renderer receives only paths the user chose
        // in this dialog, and the backend re-canonicalizes them.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // Bounded, in-process byte serving for indexed media. No port is opened
        // and no daemon is spawned: the webview asks for an opaque id and the
        // handler re-resolves it against the encrypted store and the live root
        // list on every request. The request is answered from a bounded worker
        // pool, so a media element opening several range requests cannot block
        // the webview event loop.
        .register_asynchronous_uri_scheme_protocol(
            media::MEDIA_SCHEME,
            move |_ctx, request, responder| {
                let store = media_store.clone();
                // The responder is single-use, so it is held in an Option and moved
                // into whichever path actually answers.
                let responder = std::sync::Arc::new(std::sync::Mutex::new(Some(responder)));
                let worker_responder = responder.clone();
                // `tauri::async_runtime::spawn_blocking` would be the natural
                // choice, but a plain thread is used so the amount of concurrent
                // work is bounded by `MAX_CONCURRENT_MEDIA_REQUESTS` inside
                // `serve_media`, rather than by a runtime's unbounded task queue.
                let spawned = std::thread::Builder::new()
                    .name("hefty-media".into())
                    .spawn(move || {
                        // A panic in the resolver must not take the app down; the
                        // webview gets a bounded error instead of a dead protocol.
                        let response =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                media::serve_media(&store, &request)
                            }))
                            .unwrap_or_else(|_| media::internal_error_response());
                        if let Some(r) = worker_responder.lock().expect("responder mutex").take() {
                            r.respond(response);
                        }
                    });
                if let Err(e) = spawned {
                    // The worker could not start, so nothing will answer. Reply
                    // directly rather than leaving the media element pending.
                    eprintln!("hefty-media: worker could not start: {e}");
                    if let Some(r) = responder.lock().expect("responder mutex").take() {
                        r.respond(media::internal_error_response());
                    }
                }
            },
        )
        .setup(move |app| {
            app.manage(backend);
            window::install(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::add_folders,
            commands::remove_folder,
            commands::search,
            commands::start_indexing,
            commands::pause_indexing,
            commands::resume_indexing,
            commands::get_indexing_status,
            commands::get_preview,
            commands::open_file,
            commands::reveal_file,
            commands::copy_path,
            commands::rename_file,
            commands::image_search,
            commands::get_model_status,
            commands::prepare_models,
            commands::update_settings,
            commands::list_quarantine,
            commands::rebuild_index,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Hefty Search");
}

/// Shared helper so both `run` and tests can map errors consistently.
pub fn describe_error(e: &HeftyError) -> String {
    format!("{} ({})", e.message, e.kind.as_str())
}

/// Re-exported so `main.rs` can name the error type without a deep path.
pub use error::ErrorKind as PublicErrorKind;

/// Convenience used by the CLI smoke test.
pub fn open_backend(
    index_dir: std::path::PathBuf,
    model_root: std::path::PathBuf,
) -> Result<AppState> {
    AppState::open(index_dir, model_root)
}

/// Marker so `ErrorKind` stays reachable from the crate root for the binary.
pub fn kind_of(e: &HeftyError) -> ErrorKind {
    e.kind
}
