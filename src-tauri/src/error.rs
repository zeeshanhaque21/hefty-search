//! Typed, user-actionable errors.
//!
//! Every failure that can reach the renderer is serialized as
//! `{"kind":"...","message":"...","action":"...","detail":...}` so the UI can
//! show a real remediation instead of a generic string.

use serde::Serialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Stable machine-readable discriminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// Filesystem or OS-level failure.
    Io,
    /// Path escaped a selected root, or was otherwise not permitted.
    Forbidden,
    /// The caller's arguments were structurally invalid.
    InvalidArgument,
    /// Requested content could not be found.
    NotFound,
    /// Authenticated decryption failed; the row is quarantined, never empty.
    Corrupt,
    /// A required model or dependency is absent.
    Unavailable,
    /// Extraction/OCR failed for a specific file.
    Extraction,
    /// Durable store failure.
    Storage,
    /// Key storage (Keychain / DPAPI) failure.
    Keychain,
    /// Indexing was paused.
    Paused,
    /// Not implemented on this platform yet.
    Unsupported,
    /// Anything unclassified.
    Internal,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Io => "io",
            ErrorKind::Forbidden => "forbidden",
            ErrorKind::InvalidArgument => "invalidArgument",
            ErrorKind::NotFound => "notFound",
            ErrorKind::Corrupt => "corrupt",
            ErrorKind::Unavailable => "unavailable",
            ErrorKind::Extraction => "extraction",
            ErrorKind::Storage => "storage",
            ErrorKind::Keychain => "keychain",
            ErrorKind::Paused => "paused",
            ErrorKind::Unsupported => "unsupported",
            ErrorKind::Internal => "internal",
        }
    }
}

/// Human-readable form of an `io::ErrorKind`.
///
/// `io::Error` has no such method of its own, and its `Display` often leaks an
/// OS string. This gives a stable phrase the remediation table can key on.
pub trait ErrorKindMessage {
    fn kind_message(&self) -> String;
}

impl ErrorKindMessage for std::io::Error {
    fn kind_message(&self) -> String {
        use std::io::ErrorKind as K;
        let s = match self.kind() {
            K::NotFound => "no such file or directory",
            K::PermissionDenied => "permission denied",
            K::AlreadyExists => "already exists",
            K::InvalidInput => "invalid input",
            K::InvalidData => "invalid data",
            K::WriteZero => "write zero",
            K::UnexpectedEof => "unexpected end of file",
            K::Interrupted => "interrupted",
            K::Unsupported => "unsupported",
            K::OutOfMemory => "out of memory",
            K::TimedOut => "timed out",
            K::WouldBlock => "resource busy",
            K::BrokenPipe => "broken pipe",
            K::NotADirectory => "not a directory",
            K::IsADirectory => "is a directory",
            K::DirectoryNotEmpty => "directory not empty",
            K::StorageFull => "not enough space",
            K::QuotaExceeded => "disk quota exceeded",
            K::FileTooLarge => "file too large",
            K::ResourceBusy => "resource busy",
            K::CrossesDevices => "path crosses filesystems",
            _ => "unknown error",
        };
        s.to_string()
    }
}

/// Backend error carrying an actionable message.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct HeftyError {
    pub kind: ErrorKind,
    /// Plain-language summary shown to the user.
    pub message: String,
    /// Concrete remediation the user can take.
    pub action: String,
    /// Optional offending path or record.
    pub path: Option<PathBuf>,
    /// Optional short technical context (never contains file content).
    pub detail: Option<String>,
}

impl HeftyError {
    pub fn new(kind: ErrorKind, message: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            action: action.into(),
            path: None,
            detail: None,
        }
    }

    pub fn with_path(mut self, path: impl AsRef<Path>) -> Self {
        self.path = Some(path.as_ref().to_path_buf());
        self
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn io(context: &str, path: impl AsRef<Path>, err: &std::io::Error) -> Self {
        Self::new(
            ErrorKind::Io,
            format!("{context}: {}", err.kind_message()),
            action_for_io(&err.kind_message()),
        )
        .with_path(path)
        .with_detail(err.to_string())
    }

    pub fn storage(context: &str, err: impl std::fmt::Display) -> Self {
        Self::new(
            ErrorKind::Storage,
            context,
            "Restart Hefty Search. If it persists, the index location may be unwritable.",
        )
        .with_detail(err.to_string())
    }

    pub fn corrupt(what: &str, detail: impl Into<String>) -> Self {
        Self::new(
            ErrorKind::Corrupt,
            format!("{what} failed its integrity check and was quarantined"),
            "Run the rebuild action to re-extract the affected files.",
        )
        .with_detail(detail.into())
    }

    pub fn unsupported(what: &str, platform: &str) -> Self {
        Self::new(
            ErrorKind::Unsupported,
            format!("{what} is not available on {platform}"),
            "Use the supported platform, or disable the feature that requested it.",
        )
    }
}

fn action_for_io(kind: &str) -> String {
    match kind {
        "permission denied" => {
            "Grant Hefty Search access to the folder in System Settings, then retry."
        }
        "no such file or directory" => "The file moved or was deleted. Rescan the folder.",
        "not enough space" => "Free disk space and retry.",
        "resource busy" => "Close the file in another application and retry.",
        "is a directory" | "not a directory" => "Select a regular file.",
        _ => "Retry. If it persists, rescan the folder or check the original file.",
    }
    .to_string()
}

impl Serialize for HeftyError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let path = self.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let mut st = s.serialize_struct("HeftyError", 5)?;
        st.serialize_field("kind", &self.kind)?;
        st.serialize_field("message", &self.message)?;
        st.serialize_field("action", &self.action)?;
        match &path {
            Some(p) => st.serialize_field("path", p)?,
            None => st.serialize_field("path", &Option::<String>::None)?,
        }
        match &self.detail {
            Some(d) => st.serialize_field("detail", d)?,
            None => st.serialize_field("detail", &Option::<String>::None)?,
        }
        st.end()
    }
}

// Tauri already provides `impl<T: Serialize> From<T> for InvokeError`, so the
// structured payload above is what actually reaches the renderer. No extra
// conversion impl is needed (and adding one would conflict with tauri's).

pub type Result<T> = std::result::Result<T, HeftyError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_camel_case_kind_with_action() {
        let e = HeftyError::new(ErrorKind::Corrupt, "bad row", "rebuild").with_path("/tmp/x");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "corrupt");
        assert_eq!(v["message"], "bad row");
        assert_eq!(v["action"], "rebuild");
        assert_eq!(v["path"], "/tmp/x");
    }

    #[test]
    fn permission_denied_has_keychain_remediation() {
        let err = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let e = HeftyError::io("read", "/x", &err);
        assert!(e.action.contains("System Settings"));
        assert_eq!(e.kind.as_str(), "io");
    }
}
