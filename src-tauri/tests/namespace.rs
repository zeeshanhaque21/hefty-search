//! Storage-namespace regression tests.
//!
//! Pure constants and pure functions only. These tests construct no keyring
//! entry, read no credentials, and touch no index directory on disk: they
//! assert the declared namespace so a future edit cannot quietly point this app
//! at the reference application's data or keychain service.
//!
//! The approved identifier is fixed by docs/CONTRACTS.md. The app must never
//! reuse the reference application's Hefty data directory, keychain service, or
//! `com.heftysearch.app` identity, because doing so would read, overwrite, or
//! decrypt someone else's index.

/// The one approved identifier. Mirrors `tauri.conf.json`; the drift test below
/// asserts the two cannot diverge.
const APPROVED_IDENTIFIER: &str = "com.zeeshanhaque.heftysearch";

/// Strings that identify the reference application and must never appear in this
/// app's data path, keychain service, or identifier.
///
/// Deliberately precise. A loose marker such as `heftysearch.index` would also
/// match the APPROVED service `com.zeeshanhaque.heftysearch.index`, so the test
/// would fail on correct code. What actually distinguishes the reference app is
/// its reverse-DNS domain (`com.heftysearch`) and its data directory name
/// (`HeftySearch`, capitalised, which this app's namespace never contains).
const REFERENCE_NAMESPACE_MARKERS: &[&str] = &["com.heftysearch", "HeftySearch"];

/// The identifier declared in the real Tauri config, read at compile time from
/// the file Tauri itself loads.
fn configured_identifier() -> String {
    let raw = include_str!("../tauri.conf.json");
    let v: serde_json::Value =
        serde_json::from_str(raw).expect("tauri.conf.json must stay valid JSON");
    v["identifier"]
        .as_str()
        .expect("tauri.conf.json must declare a string identifier")
        .to_string()
}

/// The keychain service the crypto layer will actually ask the OS for.
///
/// Derived from a pure constant so this test never constructs a keyring entry
/// or opens the OS key store.
fn declared_keychain_service() -> String {
    hefty_search::crypto::keychain_service_for_tests()
}

#[test]
fn tauri_config_identifier_is_the_approved_namespace() {
    let identifier = configured_identifier();
    assert_eq!(
        identifier, APPROVED_IDENTIFIER,
        "the bundle identifier must be the approved unique namespace; Tauri derives the app's \
         data directory, preferences domain, and macOS bundle identity from it"
    );
}

#[test]
fn configured_identifier_and_declared_constant_cannot_drift() {
    assert_eq!(
        hefty_search::APP_IDENTIFIER,
        configured_identifier(),
        "src/lib.rs APP_IDENTIFIER must equal tauri.conf.json; one source of truth, no drift"
    );
}

#[test]
fn default_index_dir_basename_is_the_approved_namespace() {
    let dir = hefty_search::default_index_dir();
    let basename = dir
        .file_name()
        .and_then(|n| n.to_str())
        .expect("the index directory must have a name");

    assert_eq!(
        basename, APPROVED_IDENTIFIER,
        "the on-disk storage directory must be namespaced to this app, not a generic or \
         reference-application name"
    );
}

#[test]
fn derived_model_root_stays_inside_the_unique_app_directory() {
    let index_dir = hefty_search::default_index_dir();
    let models = hefty_search::default_model_root();

    assert_eq!(
        models.parent(),
        Some(index_dir.as_path()),
        "the model root must live directly under the unique app index directory"
    );
    assert_eq!(models.file_name().and_then(|n| n.to_str()), Some("models"));
    for marker in REFERENCE_NAMESPACE_MARKERS {
        assert!(
            !models.to_string_lossy().contains(marker),
            "the model root must not reference {marker:?}: {models:?}"
        );
    }
}

#[test]
fn keychain_service_is_the_approved_namespace_and_is_unique() {
    let service = declared_keychain_service();

    assert_eq!(
        service,
        format!("{APPROVED_IDENTIFIER}.index"),
        "the keychain service must be namespaced to this app, so it can never collide with or \
         read another application's stored index key"
    );
    assert!(
        service.starts_with(APPROVED_IDENTIFIER),
        "the service must be derived from the approved identifier, got: {service}"
    );
    // The data directory and the keychain entry must not be the same string, so
    // a future rename cannot make one silently stand in for the other.
    assert_ne!(
        hefty_search::default_index_dir()
            .file_name()
            .and_then(|n| n.to_str()),
        Some(service.as_str()),
        "the storage directory name and the keychain service must stay distinct"
    );
}

#[test]
fn no_reference_application_namespace_leaks_into_any_our_storage_name() {
    let names = [
        configured_identifier(),
        hefty_search::APP_IDENTIFIER.to_string(),
        hefty_search::default_index_dir()
            .to_string_lossy()
            .into_owned(),
        hefty_search::default_model_root()
            .to_string_lossy()
            .into_owned(),
        declared_keychain_service(),
    ];
    for name in &names {
        for marker in REFERENCE_NAMESPACE_MARKERS {
            assert!(
                !name.contains(marker),
                "{name:?} must not contain the reference namespace {marker:?}"
            );
        }
    }
    // The reference app's own identifier is called out separately, because
    // "com.heftysearch.app" must never be adopted verbatim.
    assert!(!names.iter().any(|n| n == "com.heftysearch.app"));
}
