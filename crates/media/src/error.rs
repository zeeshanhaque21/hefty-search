//! Typed failures for media extraction.
//!
//! Every variant names the program or limit that failed so the caller can show a
//! real remediation. Error text is scrubbed of absolute paths before it leaves the
//! crate: media lives under user directories and transcripts are private content.

use std::path::Path;

use thiserror::Error;

/// Maximum characters of tool stderr kept in an error message.
const STDERR_EXCERPT_LIMIT: usize = 500;

/// Replace absolute paths with their file name so errors can be surfaced or logged.
///
/// Longest path first, otherwise a nested path can be partially rewritten by a
/// shorter prefix and leave the tail of the path exposed.
pub fn redact_paths(text: &str, paths: &[&Path]) -> String {
    let mut owned: Vec<String> = paths
        .iter()
        .map(|p| p.as_os_str().to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
        .collect();
    owned.sort_by_key(|path| std::cmp::Reverse(path.len()));

    let mut out = text.to_owned();
    for path in owned {
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "<file>".to_owned());
        out = out.replace(&path, &name);
    }
    out
}

fn excerpt(stderr: &str) -> String {
    let trimmed = stderr.trim();
    if trimmed.chars().count() <= STDERR_EXCERPT_LIMIT {
        return trimmed.to_owned();
    }
    let head: String = trimmed.chars().take(STDERR_EXCERPT_LIMIT).collect();
    format!("{head}...")
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum MediaError {
    /// A required external program is not on PATH or at the configured path.
    #[error("required tool `{program}` was not found or is not executable")]
    ToolNotFound {
        /// Program name or configured path.
        program: String,
    },

    /// The program ran but exited non-zero. No partial output is returned.
    #[error("`{program}` exited with status {status}: {stderr}")]
    ToolFailed {
        /// Program name.
        program: String,
        /// Exit status, or `None` when the process was signalled.
        status: String,
        /// Bounded, path-scrubbed stderr excerpt.
        stderr: String,
    },

    /// The program exceeded its wall-clock budget and was terminated.
    #[error("`{program}` exceeded its {budget_ms}ms budget and was terminated")]
    TimedOut {
        /// Program name.
        program: String,
        /// Configured budget in milliseconds.
        budget_ms: u64,
    },

    /// The caller cancelled extraction. No partial output is returned.
    #[error("extraction was cancelled")]
    Cancelled,

    /// The ASR model file is missing.
    #[error("speech model `{name}` is missing; run the model download step first")]
    ModelMissing {
        /// Model file name.
        name: String,
    },

    /// The ASR model bytes do not match the pinned digest.
    #[error("speech model `{name}` failed verification: expected {expected}, computed {actual}")]
    ModelVerificationFailed {
        /// Model file name.
        name: String,
        /// Digest pinned in configuration.
        expected: String,
        /// Digest computed over the bytes on disk.
        actual: String,
    },

    /// A bound was exceeded. Checked before expensive decode work where possible.
    #[error("{limit} is {observed}, which exceeds the {bound} bound")]
    LimitExceeded {
        /// Human name of the bound, e.g. `input duration`.
        limit: String,
        /// Value measured from the input.
        observed: String,
        /// Configured ceiling.
        bound: String,
    },

    /// A tool succeeded but its output could not be understood.
    #[error("`{program}` produced unreadable output: {reason}")]
    InvalidOutput {
        /// Program name.
        program: String,
        /// Why parsing failed.
        reason: String,
    },

    /// A filesystem operation failed. Path text is scrubbed.
    #[error("{action} failed for `{name}`: {source}")]
    Io {
        /// What the crate was attempting.
        action: String,
        /// File name only.
        name: String,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
}

impl MediaError {
    /// Stable machine-readable code for UI remediation tables.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ToolNotFound { .. } => "media/tool_not_found",
            Self::ToolFailed { .. } => "media/tool_failed",
            Self::TimedOut { .. } => "media/timed_out",
            Self::Cancelled => "media/cancelled",
            Self::ModelMissing { .. } => "media/model_missing",
            Self::ModelVerificationFailed { .. } => "media/model_verification_failed",
            Self::LimitExceeded { .. } => "media/limit_exceeded",
            Self::InvalidOutput { .. } => "media/invalid_output",
            Self::Io { .. } => "media/io",
        }
    }

    /// Build an `Io` error that exposes only the file name.
    pub fn io(action: &str, path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            action: action.to_owned(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "<file>".to_owned()),
            source,
        }
    }

    pub(crate) fn tool_failed(program: &str, status: &str, stderr: &str, paths: &[&Path]) -> Self {
        Self::ToolFailed {
            program: program.to_owned(),
            status: status.to_owned(),
            stderr: excerpt(&redact_paths(stderr, paths)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_absolute_paths_to_file_name() {
        let out = redact_paths(
            "cannot open /home/alice/Media/clip.mp4",
            &[Path::new("/home/alice/Media/clip.mp4")],
        );
        assert_eq!(out, "cannot open clip.mp4");
    }

    #[test]
    fn longest_path_wins_so_nested_paths_are_fully_scrubbed() {
        let paths = [Path::new("/home/a/b"), Path::new("/home/a/b/secret.wav")];
        let out = redact_paths("failed /home/a/b/secret.wav", &paths);
        assert!(!out.contains("/home/a/b"), "leaked parent path: {out}");
    }

    #[test]
    fn excerpt_is_truncated_to_bound() {
        let long = "x".repeat(STDERR_EXCERPT_LIMIT + 50);
        let out = excerpt(&long);
        assert!(out.ends_with("..."));
        assert_eq!(out.chars().count(), STDERR_EXCERPT_LIMIT + 3);
    }

    #[test]
    fn excerpt_trims_surrounding_whitespace() {
        assert_eq!(excerpt("  boom \n"), "boom");
    }
}
