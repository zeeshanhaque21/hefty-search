use serde::{Deserialize, Serialize};

/// Readiness and progress of the local model set.
///
/// Serialises with camelCase field names for the Tauri bridge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    /// True when every pinned file verified and both spaces can embed.
    pub ready: bool,
    /// True while a `prepare_models` run for this model root is in flight in this process.
    pub downloading: bool,
    /// Download completion in `0.0..=1.0`. `0.0` when idle.
    pub progress: f32,
    /// Actionable, user-presentable state description. Names the actual model and problem.
    pub message: String,
}

impl Default for ModelStatus {
    fn default() -> Self {
        Self {
            ready: false,
            downloading: false,
            progress: 0.0,
            message: String::new(),
        }
    }
}

/// One progress tick emitted by [`crate::prepare_models`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelProgress {
    /// Bytes of the whole pinned set that are present and digest-verified so far.
    pub downloaded_bytes: u64,
    /// Total bytes across every pinned file.
    pub total_bytes: u64,
    /// Actionable description of the current step.
    pub message: String,
}

impl ModelProgress {
    /// Completion fraction in `0.0..=1.0`.
    #[must_use]
    pub fn fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.downloaded_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }
}
