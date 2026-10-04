//! Path safety: canonicalization, symlink-escape rejection and rename validation.
//!
//! Nothing outside an explicitly selected root is ever opened, indexed or acted
//! on. Validation happens on canonical paths so a symlink or `..` cannot walk
//! out of a selected folder.

use crate::error::{ErrorKind, HeftyError, Result};
use std::path::{Component, Path, PathBuf};

/// Maximum path length accepted from user input.
const MAX_PATH_LEN: usize = 4096;

/// Resolve `candidate` and confirm it stays inside `root`.
pub fn resolve_in(candidate: &Path, root: &Path) -> Result<PathBuf> {
    resolve_within(candidate, std::slice::from_ref(&root.to_path_buf()))
}

/// Resolve `candidate` and confirm it stays inside one of `roots`.
///
/// Both sides are canonicalized, so symlinks pointing outside a selected root
/// are rejected rather than followed.
pub fn resolve_within(candidate: &Path, roots: &[PathBuf]) -> Result<PathBuf> {
    if candidate.as_os_str().len() > MAX_PATH_LEN {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "That path is too long",
            "Choose a shorter path or a folder closer to the volume root.",
        ));
    }
    let canonical = canonicalize(candidate)?;
    for root in roots {
        let root = canonicalize(root)?;
        if canonical == root || canonical.starts_with(&root) {
            return Ok(canonical);
        }
    }
    Err(HeftyError::new(
        ErrorKind::Forbidden,
        "That item is outside the folders you selected",
        "Add its folder to the index, then retry.",
    )
    .with_path(candidate))
}

/// Canonicalize without requiring the final component to exist (used for rename targets).
pub fn canonicalize_parent(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().ok_or_else(|| {
        HeftyError::new(
            ErrorKind::InvalidArgument,
            "That item has no parent folder",
            "Choose a different item.",
        )
    })?;
    let base = canonicalize(parent)?;
    let name = path.file_name().ok_or_else(|| {
        HeftyError::new(
            ErrorKind::InvalidArgument,
            "That name is not usable",
            "Choose a different name.",
        )
    })?;
    Ok(base.join(name))
}

pub fn canonicalize(path: &Path) -> Result<PathBuf> {
    std::fs::canonicalize(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => HeftyError::new(
            ErrorKind::NotFound,
            "That item no longer exists",
            "Rescan the folder to refresh the index.",
        )
        .with_path(path),
        std::io::ErrorKind::PermissionDenied => HeftyError::new(
            ErrorKind::Forbidden,
            "Hefty Search is not allowed to read that item",
            "Grant folder access in System Settings, then retry.",
        )
        .with_path(path),
        _ => HeftyError::io("Could not resolve path", path, &e),
    })
}

/// Validate a user-supplied new file name. Path separators, traversal and
/// control characters are rejected before any filesystem mutation.
pub fn validate_new_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "The new name is empty",
            "Enter a file name.",
        ));
    }
    if trimmed.len() > 255 {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "That name is too long",
            "Use a shorter name (255 characters maximum).",
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "That name is not usable",
            "Choose a different name.",
        ));
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "A file name cannot contain a path separator",
            "Use a plain name without / or \\.",
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "That name contains control characters",
            "Remove the control characters and retry.",
        ));
    }
    if trimmed.contains(':') {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "A file name cannot contain a colon",
            "Remove the colon and retry.",
        ));
    }
    Ok(())
}

/// True when the path walks above its own root.
///
/// `/a/b/../c` is harmless: it resolves back inside itself, so it is not
/// traversal. `/a/../../c` and any leading `..` are traversal, because they
/// escape. This mirrors what `canonicalize` would do, applied before any
/// filesystem access.
pub fn has_traversal(path: &Path) -> bool {
    let mut depth: i64 = 0;
    for c in path.components() {
        match c {
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            Component::Normal(_) => depth += 1,
            // A rooted path or prefix resets the running depth.
            Component::RootDir | Component::Prefix(_) => depth = 0,
            Component::CurDir => {}
        }
    }
    false
}

/// True when the entry is a downloaded-cloud placeholder rather than real bytes.
///
/// On macOS the dataless flag marks an iCloud/Drive stub whose content is not
/// present locally. Reading it would trigger a network download, so it is
/// skipped instead.
pub fn is_cloud_placeholder(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        // `st_flags` and UF_DATALESS come from the Darwin MetadataExt.
        use std::os::darwin::fs::MetadataExt;
        // UF_DATALESS == 0x0000_0040
        const UF_DATALESS: u32 = 0x40;
        match std::fs::symlink_metadata(path) {
            Ok(m) => (m.st_flags() & UF_DATALESS) != 0,
            Err(_) => false,
        }
    }
    #[cfg(windows)]
    {
        use windows_placeholder_reexport::is_dataless;
        is_dataless(path)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = path;
        false
    }
}

#[cfg(windows)]
mod windows_placeholder_reexport {
    /// Windows exposes cloud placeholders through reparse points. Reading
    /// FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS would hydrate the file, so the
    /// backend only refuses the FILE_ATTRIBUTE_OFFLINE bit.
    pub fn is_dataless(path: &std::path::Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
        const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
        match std::fs::symlink_metadata(path) {
            Ok(m) => {
                let attrs = m.file_attributes();
                (attrs & FILE_ATTRIBUTE_OFFLINE) != 0
                    || (attrs & FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
            }
            Err(_) => false,
        }
    }
}

/// Classify by extension. Unknown extensions return `None` so the walker can
/// skip them rather than guessing.
pub fn classify_extension(ext: &str) -> Option<crate::model::MediaKind> {
    use crate::model::MediaKind;
    match ext {
        "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "heic" | "heif" | "gif" | "bmp"
        | "avif" => Some(MediaKind::Photo),
        "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => Some(MediaKind::Video),
        "mp3" | "m4a" | "wav" | "flac" | "aac" | "ogg" | "aiff" => Some(MediaKind::Audio),
        "pdf" | "docx" | "doc" | "pptx" | "ppt" | "xlsx" | "xls" | "epub" | "txt" | "md"
        | "markdown" | "rtf" | "csv" | "json" | "log" | "html" | "htm" | "pages" | "numbers"
        | "key" => Some(MediaKind::Document),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_names() {
        for bad in ["../x", "..", ".", "", "  ", "a/b", "a\\b", "a:b", "a\u{0}b"] {
            assert!(validate_new_name(bad).is_err(), "should reject {bad:?}");
        }
        assert!(validate_new_name("report 2024.pdf").is_ok());
    }

    #[test]
    fn detects_traversal_components() {
        assert!(has_traversal(Path::new("/a/../../b")));
        assert!(!has_traversal(Path::new("/a/b/../c")));
    }

    #[test]
    fn resolve_within_rejects_escape() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let inside = root.path().join("ok.txt");
        std::fs::write(&inside, b"x").unwrap();
        let outside = other.path().join("nope.txt");
        std::fs::write(&outside, b"x").unwrap();

        let roots = vec![root.path().to_path_buf()];
        assert!(resolve_within(&inside, &roots).is_ok());
        let err = resolve_within(&outside, &roots).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
    }

    #[test]
    fn resolve_within_rejects_symlink_escape() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let target = other.path().join("secret.txt");
        std::fs::write(&target, b"secret").unwrap();
        let link = root.path().join("link.txt");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let roots = vec![root.path().to_path_buf()];
        let err = resolve_within(&link, &roots).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
    }

    #[test]
    fn classify_maps_known_types_only() {
        use crate::model::MediaKind;
        assert_eq!(classify_extension("PDF"), None);
        assert_eq!(classify_extension("pdf"), Some(MediaKind::Document));
        assert_eq!(classify_extension("heic"), Some(MediaKind::Photo));
        assert_eq!(classify_extension("xyz"), None);
    }
}
