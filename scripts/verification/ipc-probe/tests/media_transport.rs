//! Media-specific native IPC transport proof, through the real `get_preview`
//! production command macro.
//!
//! Scope, stated plainly:
//!
//! - REAL: the production `#[tauri::command]` wrapper, `generate_handler!`
//!   dispatch, real argument-name resolution, real serde, real `Store` with a
//!   `FixedKeyProvider` (never the OS keychain), real occurrence rows, and a real
//!   source file copied from a project fixture.
//! - NOT REAL: no model load, no ASR, no frame decode, no media bytes served
//!   over the `hefty-media://` protocol, no native window, no webview.
//!   `MockRuntime` is a transport shim, so nothing here is a native UI E2E and
//!   nothing here proves semantic retrieval.
//!
//! The occurrence transcript and the stored duration used below are SYNTHETIC
//! test data, labelled as such. They are never presented as ASR output or as a
//! decoder measurement of the fixture.

use frontend_ipc_probe as probe;
use serde_json::json;

/// A wrong argument name must be refused by the ARGUMENT PARSER of a registered
/// command, naming the argument it wanted. An unregistered command cannot
/// produce that: it fails earlier, at command lookup, so an assertion of the
/// form "the message names `resultId`" is what separates the two outcomes.
///
/// This is the guard against the harness's own false positive: a handler lookup
/// miss and an argument-binding miss both arrive as `Err`, so a test that only
/// asks for "some error" passes either way.
#[test]
fn a_bad_argument_name_fails_at_the_parser_not_at_command_lookup() {
    let dir = tempfile::tempdir_in(probe::scratch_root()).unwrap();
    let app = probe::build_app(dir.path().join("index"), dir.path().join("models"));

    let err = probe::invoke(&app, "get_preview", json!({ "id": "result-under-test" }))
        .expect_err("`id` is not a `get_preview` argument; the parser must refuse it");

    let rendered = err.to_string();
    println!("get_preview (bad arg name) rejected: {rendered}");

    assert!(
        rendered.contains("resultId"),
        "a registered command must name the argument it could not find, got: {rendered}"
    );
    assert!(
        !rendered.contains("not found"),
        "this must be an argument-binding failure, not a command-lookup miss: {rendered}"
    );
}