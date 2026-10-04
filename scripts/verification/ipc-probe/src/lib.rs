//! Native transport probe for the frontend IPC wire.
//!
//! Scope, stated plainly: this proves **transport compatibility**. The app runs
//! on `MockRuntime`, so there is no webview and no native window. What is real
//! is everything that decides whether a payload is accepted:
//!
//! - the production `#[tauri::command]` wrappers on
//!   `hefty_search::commands::{search, image_search, update_settings,
//!   get_preview, remove_folder, rename_file, get_state}`
//! - `tauri::generate_handler!` command dispatch
//! - the real argument-name resolution and `serde` deserialization of
//!   `SearchQuery`, `ImageSearchQuery` and `SettingsPatch`
//! - the real `AppState`, real `Store`, real `SearchIndex`
//!
//! It does NOT prove embedding search, OCR, or image similarity work; those are
//! gated on models this slice deliberately does not load. `MockRuntime` is a
//! transport shim, not a full native UI E2E.

use serde_json::{json, Value};
// `manage` and `get_webview_window` are Manager trait methods.
use tauri::Manager;

/// Builds the probe app with the real production command wrappers.
///
/// # Panics
/// If the real backend state cannot be opened, because every test here needs a
/// live `AppState`.
pub fn build_app(
    index_dir: std::path::PathBuf,
    model_root: std::path::PathBuf,
) -> tauri::App<tauri::test::MockRuntime> {
    // seed is synthetic: FixedKeyProvider never touches the OS keychain.
    let state = hefty_search::state::AppState::open_for_test(index_dir, model_root, 42)
        .expect("open real AppState for test");

    // Registered directly after build rather than in a `setup` hook: under
    // MockRuntime the hook does not run, and registering here is equivalent for
    // transport purposes. Same `State<Backend>` the production `run()` manages.
    let app = tauri::test::mock_builder()
        .invoke_handler(tauri::generate_handler![
            hefty_search::commands::search,
            hefty_search::commands::image_search,
            hefty_search::commands::update_settings,
            // Registered because the transport cases below claim coverage for
            // them. An unregistered command answers every request with
            // "Command X not found", which looks like "some error" and lets an
            // argument-binding assertion pass without ever binding an argument.
            hefty_search::commands::get_preview,
            hefty_search::commands::remove_folder,
            hefty_search::commands::rename_file,
            hefty_search::commands::get_state,
        ])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("build probe app with real commands");

    app.manage(state);

    // Registered with the manager so `invoke` can look it up by label. The
    // window itself is only a transport endpoint here; nothing is rendered.
    tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("build probe webview");

    app
}

/// The project-local scratch root every probe temp dir is created under.
///
/// Not the global temp dir: a run's evidence must stay inside `.local/`, where
/// it can be inspected and cleaned up with the rest of the scratch state.
/// `tempfile` is a dev-dependency only, so this returns the PATH and each test
/// crate calls `tempfile::tempdir_in` on it.
pub fn scratch_root() -> std::path::PathBuf {
    let base =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.local/ipc-media/scratch");
    std::fs::create_dir_all(&base).expect("create project-local scratch root");
    base
}

/// Sends one real IPC message through the production dispatch path.
///
/// The supplied body is passed unchanged. Captured-envelope tests use actual
/// adapter output; seeded media/publication tests explicitly construct inputs.
/// An error can arise from command lookup, binding, or the production handler,
/// so callers must distinguish those outcomes rather than accepting any error.
pub fn invoke(
    app: &tauri::App<tauri::test::MockRuntime>,
    cmd: &str,
    body: Value,
) -> Result<Value, Value> {
    let webview = app.get_webview_window("main").expect("probe webview");

    let request = tauri::webview::InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: if cfg!(any(windows, target_os = "android")) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        }
        .parse()
        .expect("tauri url"),
        body: tauri::ipc::InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: tauri::test::INVOKE_KEY.to_string(),
    };

    tauri::test::get_ipc_response(&webview, request).map(|body| {
        body.deserialize::<Value>()
            .expect("successful handler result must be valid JSON")
    })
}

/// Absolute path of the capture file, overridable so a clean run can point at a
/// freshly generated capture without editing any source.
pub fn capture_path() -> std::path::PathBuf {
    std::env::var_os("HEFTY_IPC_CAPTURE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("captures/envelopes.json")
        })
}

/// Loads envelopes recorded from the REAL frontend adapter by
/// `HEFTY_IPC_CAPTURE=npx vitest run tests/ui/tauriBackend.test.ts`.
///
/// These are production payloads, not hand-written JSON: if the adapter's wire
/// shape regresses, the capture changes and the probe follows it.
///
/// # Panics
/// If the capture is missing, because replaying invented payloads would defeat
/// the purpose of this harness. See README.md for the generate step.
pub fn captures() -> Value {
    let path = capture_path();
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read IPC capture {}: {e}\n\
             Regenerate it first:\n  \
             HEFTY_IPC_CAPTURE={} npx vitest run tests/ui/tauriBackend.test.ts",
            path.display(),
            path.display()
        )
    });
    serde_json::from_str(&raw).expect("capture file must be valid JSON")
}

/// One recorded adapter call: the command name and its argument envelope.
pub fn captured_call(key: &str) -> (String, Value) {
    let cap = captures();
    let entry = cap
        .get(key)
        .unwrap_or_else(|| panic!("capture is missing `{key}`"));
    (
        entry["command"]
            .as_str()
            .unwrap_or_else(|| panic!("capture `{key}` has no command"))
            .to_string(),
        entry["args"].clone(),
    )
}

/// HISTORICAL REGRESSION REPRODUCER, NOT A CURRENT CAPTURE.
///
/// This is the flat-spread payload `src/lib/tauriBackend.ts` emitted before the
/// envelope fix. The adapter no longer produces it, so it cannot come from
/// `captures/envelopes.json`. It is kept because a passing fixed envelope alone
/// would not catch a future regression back to spreading: it pins that the old
/// shape is genuinely rejected by production deserialization.
pub fn legacy_flat_spread_search_payload() -> Value {
    json!({
        "query": "quarterly report",
        "kind": "document",
        "sort": "newest",
        "folderId": "folder-under-test",
        "dateFrom": "2026-01-01T00:00:00Z",
        "dateTo": "2026-02-01T00:00:00Z",
        "limit": 25,
        "offset": 5
    })
}

/// Historical flat-spread `image_search` payload. See
/// [`legacy_flat_spread_search_payload`].
pub fn legacy_flat_spread_image_search_payload() -> Value {
    json!({
        "imagePath": "/tmp/does-not-exist.png",
        "screenCapture": false,
        "query": "blue sky",
        "limit": 10
    })
}

/// A full `Settings` object, as the Rust struct requires.
///
/// Not adapter output: the adapter only ever sends partials, and the backend
/// now accepts those as a typed `SettingsPatch`. This exists as the opposite
/// control: a complete patch of every editable field must also deserialize, so
/// a partial-patch failure can be attributed to partiality rather than to some
/// other malformation.
pub fn full_settings_payload() -> Value {
    json!({
        "settings": {
            "theme": "dark",
            "reducedMotion": true,
            "indexingMode": "manual",
            "backpackEnabled": true,
            "peopleEnabled": false,
            "peopleSupported": false,
            "resultsPerGroup": 25
        }
    })
}
