//! Source-file actions.
//!
//! Every action resolves a result id against indexed records. No action accepts
//! an arbitrary path from the renderer. Renames validate the new name, refuse
//! collisions, and cannot escape the selected root.

use crate::error::{ErrorKind, ErrorKindMessage, HeftyError, Result};
use crate::paths;
use std::path::{Path, PathBuf};

/// Resolve a stored, decrypted path against the currently selected roots.
pub fn resolve_indexed(stored_path: &str, roots: &[PathBuf]) -> Result<PathBuf> {
    let p = Path::new(stored_path);
    if paths::has_traversal(p) {
        return Err(HeftyError::new(
            ErrorKind::Forbidden,
            "That record's path is not valid",
            "Rescan the folder to rebuild this entry.",
        ));
    }
    paths::resolve_within(p, roots)
}

/// Open a file with the platform handler.
pub fn open(path: &Path) -> Result<()> {
    open_with(path, None)
}

/// Reveal a file in Finder/Explorer. Falls back to opening its parent folder
/// when the platform cannot select a file.
pub fn reveal(path: &Path) -> Result<()> {
    open_with(path, Some(true))
}

fn open_with(path: &Path, select: Option<bool>) -> Result<()> {
    let status = if cfg!(target_os = "macos") {
        let mut cmd = std::process::Command::new("/usr/bin/open");
        if select == Some(true) {
            cmd.arg("-R");
        }
        cmd.arg(path).status()
    } else if cfg!(windows) {
        let mut cmd = std::process::Command::new("explorer.exe");
        if select == Some(true) {
            // Explorer selects the file when given a path; /select, takes the
            // parent and the file name.
            if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
                cmd.arg(format!("/select,{}", parent.join(name).display()));
            } else {
                cmd.arg(path);
            }
        } else {
            cmd.arg(path);
        }
        cmd.status()
    } else {
        std::process::Command::new("xdg-open").arg(path).status()
    };

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(HeftyError::new(
            ErrorKind::Io,
            "The system declined to open that item",
            "Check that an application is installed for this file type, then retry.",
        )
        .with_path(path)),
        Err(e) => Err(HeftyError::io(
            "Could not launch the system handler",
            path,
            &e,
        )),
    }
}

/// Copy a path to the system clipboard.
pub fn copy_path(path: &Path) -> Result<()> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| {
        HeftyError::new(
            ErrorKind::Io,
            format!("Could not reach the system clipboard: {e}"),
            "Grant Hefty Search clipboard access in System Settings, then retry.",
        )
    })?;
    clipboard
        .set_text(path.to_string_lossy().into_owned())
        .map_err(|e| {
            HeftyError::new(
                ErrorKind::Io,
                format!("Could not write to the clipboard: {e}"),
                "Try again. If it persists, restart Hefty Search.",
            )
        })
}

/// Rename an indexed file in place.
///
/// The new name is rejected if it is empty, contains a separator or control
/// character, or would overwrite an existing file. Only the name changes; the
/// file stays inside its selected root.
pub fn rename(path: &Path, new_name: &str, root: &Path) -> Result<PathBuf> {
    paths::validate_new_name(new_name)?;
    let canonical_root = paths::canonicalize(root)?;
    let current = paths::resolve_in(path, &canonical_root)?;

    let target = current
        .parent()
        .ok_or_else(|| {
            HeftyError::new(
                ErrorKind::InvalidArgument,
                "That item has no parent folder",
                "Choose a file instead.",
            )
        })?
        .join(new_name);

    // Reject traversal that survived name validation (e.g. a name that is only
    // dots after normalisation).
    if paths::has_traversal(&target) || !target.starts_with(&canonical_root) {
        return Err(HeftyError::new(
            ErrorKind::Forbidden,
            "That name would move the file outside the selected folder",
            "Use a plain name without path separators.",
        ));
    }
    if target == current {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "That is already the file's name",
            "Enter a different name.",
        ));
    }
    // Refuse to clobber: overwriting is not an implicit part of a rename.
    if target.exists() {
        return Err(HeftyError::new(
            ErrorKind::InvalidArgument,
            "A file with that name already exists",
            "Choose a different name, or delete the existing file first.",
        )
        .with_path(&target));
    }

    std::fs::rename(&current, &target).map_err(|e| {
        let remediation = match e.kind() {
            std::io::ErrorKind::PermissionDenied => {
                "Check the file's permissions, or that it is not open in another application, then retry."
            }
            _ => "Retry. If it persists, the file may be read-only or on a locked volume.",
        };
        HeftyError::new(
            ErrorKind::Io,
            format!("Could not rename the file: {}", e.kind_message()),
            remediation,
        )
        .with_path(&current)
        .with_detail(e.to_string())
    })?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn lib() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("library");
        std::fs::create_dir_all(&lib).unwrap();
        (dir, lib)
    }

    #[test]
    fn rename_changes_only_the_name() {
        let (_d, lib) = lib();
        let f = lib.join("draft.txt");
        std::fs::write(&f, "body").unwrap();
        let out = rename(&f, "final.txt", &lib).unwrap();
        assert_eq!(out.file_name().unwrap(), "final.txt");
        assert_eq!(std::fs::read(&out).unwrap(), b"body");
        assert!(!f.exists());
    }

    #[test]
    fn rename_refuses_to_overwrite() {
        let (_d, lib) = lib();
        let a = lib.join("a.txt");
        let b = lib.join("b.txt");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let err = rename(&a, "b.txt", &lib).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidArgument);
        assert_eq!(
            std::fs::read(&b).unwrap(),
            b"b",
            "the existing file must be untouched"
        );
    }

    #[test]
    fn rename_rejects_separators_and_traversal() {
        let (_d, lib) = lib();
        let f = lib.join("a.txt");
        std::fs::write(&f, "a").unwrap();
        for bad in ["../escape.txt", "sub/dir.txt", "a\\b.txt", "", ".."] {
            let err = rename(&f, bad, &lib).unwrap_err();
            assert!(
                matches!(err.kind, ErrorKind::InvalidArgument | ErrorKind::Forbidden),
                "{bad:?} -> {err:?}"
            );
        }
        assert!(
            f.exists(),
            "the original must survive every rejected rename"
        );
    }

    #[test]
    fn rename_outside_the_root_is_refused() {
        let (_d, lib) = lib();
        let outside = _d.path().join("outside.txt");
        std::fs::write(&outside, "o").unwrap();
        let err = rename(&outside, "new.txt", &lib).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
    }

    #[test]
    fn resolve_indexed_rejects_a_stored_traversal_path() {
        let (_d, lib) = lib();
        let err = resolve_indexed("/docs/../../etc/passwd", &[lib]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden);
    }

    #[test]
    fn resolve_indexed_accepts_a_path_inside_a_root() {
        let (_d, lib) = lib();
        let f = lib.join("ok.txt");
        std::fs::write(&f, "x").unwrap();
        assert!(resolve_indexed(f.to_str().unwrap(), &[lib]).is_ok());
    }

    #[test]
    fn rename_to_the_same_name_is_rejected() {
        let (_d, lib) = lib();
        let f = lib.join("same.txt");
        std::fs::write(&f, "x").unwrap();
        assert_eq!(
            rename(&f, "same.txt", &lib).unwrap_err().kind,
            ErrorKind::InvalidArgument
        );
    }
}
