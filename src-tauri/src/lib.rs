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
pub mod model;
pub mod paths;
pub mod search;
pub mod state;
pub mod store;
pub mod window;

use error::{ErrorKind, HeftyError, Result};
use state::AppState;
use tauri::Manager;

/// Where the index and models live.
///
/// Kept under the app data directory rather than beside the executable, so a
/// read-only install location is not required.
pub fn default_index_dir() -> std::path::PathBuf {
    let base = dirs_next::data_dir().unwrap_or_else(std::env::temp_dir);
    base.join("HeftySearch")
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

    tauri::Builder::default()
        // Native folder picker. The renderer receives only paths the user chose
        // in this dialog, and the backend re-canonicalizes them.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let backend = AppState::open(index_dir.clone(), model_root.clone())?;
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
