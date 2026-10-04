//! Ownership of engine-created frame directories.
//!
//! Frames are private media, so the engine holds them in a directory it created
//! for exactly one call and removes when the result that owns it is dropped. The
//! directory travels inside the extraction result, so frames stay readable while
//! the caller uses them and disappear when the caller is finished.
//!
//! A durable directory supplied by
//! [`crate::MediaEngineConfig::with_frame_output_dir`] never becomes a lease and
//! is never removed through this type. That directory belongs to the caller.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::MediaError;

/// Sentinel file marking a directory as owned by one lease.
///
/// Cleanup refuses to remove a directory whose marker does not match, so a
/// renamed or substituted path can never turn a drop into a deletion of something
/// this lease does not own.
const OWNERSHIP_TOKEN: &str = ".hefty-media-owned";

/// Disambiguates concurrent leases within one process.
static LEASE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A frame directory owned by the extraction result that produced it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FrameLease {
    dir: PathBuf,
}

impl FrameLease {
    /// Create a uniquely named directory under `root`.
    ///
    /// The name combines the pid with a process-local counter, so concurrent and
    /// successive runs cannot collide.
    pub(crate) fn create(root: &Path) -> Result<Self, MediaError> {
        let unique = format!(
            "frames-{}-{}",
            std::process::id(),
            LEASE_COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        Self::create_named(root, &unique)
    }

    /// Create the lease directory under an explicit name.
    fn create_named(root: &Path, name: &str) -> Result<Self, MediaError> {
        std::fs::create_dir_all(root)
            .map_err(|e| MediaError::io("create frame directory", root, e))?;

        let dir = root.join(name);

        // Never adopt an existing directory: it could hold files from an earlier
        // run that has not been cleaned up, or belong to the caller.
        if dir.exists() {
            return Err(MediaError::io(
                "create frame lease",
                &dir,
                std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "directory already exists",
                ),
            ));
        }
        std::fs::create_dir_all(&dir).map_err(|e| MediaError::io("create frame lease", &dir, e))?;
        // Write the marker before returning, so a lease that exists always owns
        // a removable directory.
        std::fs::write(dir.join(OWNERSHIP_TOKEN), marker_for(&dir))
            .map_err(|e| MediaError::io("write frame lease marker", &dir, e))?;

        Ok(Self { dir })
    }

    /// The leased directory.
    pub(crate) fn path(&self) -> &Path {
        &self.dir
    }

    /// Whether this lease still owns its directory.
    ///
    /// Checked immediately before any deletion. `Ok` means the directory exists
    /// and carries this lease's marker.
    fn verify_ownership(&self) -> Result<(), ()> {
        if !self.dir.is_dir() {
            return Err(());
        }
        let marker = std::fs::read(self.dir.join(OWNERSHIP_TOKEN)).map_err(|_| ())?;
        if marker == marker_for(&self.dir) {
            Ok(())
        } else {
            Err(())
        }
    }
}

/// Expected marker content for a directory.
fn marker_for(dir: &Path) -> Vec<u8> {
    format!("hefty-media-frame-lease:{}\n", dir.display()).into_bytes()
}

impl Drop for FrameLease {
    fn drop(&mut self) {
        // Remove only a directory this lease provably created. A path that fails
        // the check is left alone rather than deleted on a guess.
        if self.verify_ownership().is_err() {
            return;
        }
        let _ = std::fs::remove_file(self.dir.join(OWNERSHIP_TOKEN));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lease_creates_a_unique_directory_per_call() {
        let root = tempfile::tempdir().unwrap();
        let a = FrameLease::create(root.path()).unwrap();
        let b = FrameLease::create(root.path()).unwrap();
        assert_ne!(a.path(), b.path());
        assert!(a.path().starts_with(root.path()));
        assert!(a.path().is_dir());
        assert!(b.path().is_dir());
    }

    #[test]
    fn lease_refuses_to_adopt_an_existing_directory() {
        let root = tempfile::tempdir().unwrap();
        let taken = root.path().join("already-taken");
        std::fs::create_dir_all(&taken).unwrap();
        std::fs::write(taken.join("unrelated.txt"), b"caller data").unwrap();

        let err = FrameLease::create_named(root.path(), "already-taken")
            .map(|_| ())
            .unwrap_err();
        assert_eq!(err.code(), "media/io");
        // The pre-existing directory and its contents are untouched.
        assert!(taken.join("unrelated.txt").is_file());
    }

    #[test]
    fn drop_removes_only_its_own_directory() {
        let root = tempfile::tempdir().unwrap();
        let bystander = root.path().join("keep-me");
        std::fs::create_dir_all(&bystander).unwrap();
        std::fs::write(bystander.join("data.txt"), b"caller data").unwrap();

        let path = {
            let lease = FrameLease::create(root.path()).unwrap();
            let path = lease.path().to_path_buf();
            std::fs::write(path.join("frame-0000.jpg"), b"jpeg").unwrap();
            assert!(path.is_dir());
            path
        };

        assert!(!path.exists(), "leased directory survived its drop");
        assert!(bystander.is_dir(), "drop removed an unrelated directory");
        assert!(
            bystander.join("data.txt").is_file(),
            "drop removed a caller's file"
        );
        assert!(root.path().is_dir(), "drop removed the shared root");
    }

    #[test]
    fn drop_refuses_a_directory_whose_marker_was_removed() {
        let root = tempfile::tempdir().unwrap();
        let path = {
            let lease = FrameLease::create(root.path()).unwrap();
            let path = lease.path().to_path_buf();
            // Simulate a directory that is no longer provably ours.
            std::fs::remove_file(path.join(OWNERSHIP_TOKEN)).unwrap();
            path
        };
        assert!(
            path.is_dir(),
            "a directory without its ownership marker must not be deleted"
        );
    }

    #[test]
    fn drop_refuses_a_directory_with_a_foreign_marker() {
        let root = tempfile::tempdir().unwrap();
        let path = {
            let lease = FrameLease::create(root.path()).unwrap();
            let path = lease.path().to_path_buf();
            std::fs::write(path.join(OWNERSHIP_TOKEN), b"someone else's marker").unwrap();
            path
        };
        assert!(
            path.is_dir(),
            "a directory with a foreign marker must not be deleted"
        );
    }

    #[test]
    fn a_replaced_directory_is_not_deleted() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("frames-swap-test");
        // A genuine lease: marker written by the lease itself.
        let lease = FrameLease { dir: dir.clone() };
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(OWNERSHIP_TOKEN), marker_for(&dir)).unwrap();
        assert!(lease.verify_ownership().is_ok(), "a genuine lease verifies");

        // Put a foreign file in the directory, then remove the marker. This is
        // what an untrusted swap at the same path would look like.
        std::fs::write(dir.join("someone-elses-file.txt"), b"not ours").unwrap();
        std::fs::remove_file(dir.join(OWNERSHIP_TOKEN)).unwrap();

        drop(lease);
        assert!(
            dir.join("someone-elses-file.txt").is_file(),
            "a directory whose marker was removed must not be deleted"
        );
        assert!(dir.is_dir());
    }

    #[test]
    fn drop_is_idempotent_when_the_directory_is_already_gone() {
        let root = tempfile::tempdir().unwrap();
        let lease = FrameLease::create(root.path()).unwrap();
        std::fs::remove_dir_all(lease.path()).unwrap();
        // Must not panic.
        drop(lease);
    }

    #[test]
    fn marker_is_bound_to_its_own_directory() {
        let root = tempfile::tempdir().unwrap();
        let a = FrameLease::create(root.path()).unwrap();
        let b = FrameLease::create(root.path()).unwrap();
        assert_ne!(marker_for(a.path()), marker_for(b.path()));
    }
}
