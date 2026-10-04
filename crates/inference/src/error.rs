use serde::Serialize;

/// Stable, machine-readable classification of an [`InferenceError`].
///
/// The string form is what the backend surfaces to the UI so it can pick an actionable message
/// instead of showing a generic failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    /// A pinned model file is not present under the model root.
    ModelsMissing,
    /// A file is present but its SHA-256 does not match the pinned digest.
    ChecksumMismatch,
    /// A file is present, digest-verified, but ONNX Runtime or the tokenizer could not load it.
    ModelUnreadable,
    /// The pinned manifest is missing, unparsable, or internally inconsistent.
    ManifestInvalid,
    /// A download failed or returned an unusable response.
    DownloadFailed,
    /// An image could not be decoded.
    ImageDecodeFailed,
    /// An image exceeded the bounded decode budget.
    ImageTooLarge,
    /// Input text was empty or whitespace only.
    EmptyInput,
    /// `load()` has not been called yet.
    NotLoaded,
    /// A session produced a tensor with an unexpected name, shape, or dtype.
    UnexpectedModelOutput,
    /// Local filesystem or process failure.
    Io,
    /// ONNX Runtime reported an internal failure.
    Runtime,
}

impl ErrorCode {
    /// The wire form of this code.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelsMissing => "modelsMissing",
            Self::ChecksumMismatch => "checksumMismatch",
            Self::ModelUnreadable => "modelUnreadable",
            Self::ManifestInvalid => "manifestInvalid",
            Self::DownloadFailed => "downloadFailed",
            Self::ImageDecodeFailed => "imageDecodeFailed",
            Self::ImageTooLarge => "imageTooLarge",
            Self::EmptyInput => "emptyInput",
            Self::NotLoaded => "notLoaded",
            Self::UnexpectedModelOutput => "unexpectedModelOutput",
            Self::Io => "io",
            Self::Runtime => "runtime",
        }
    }
}

/// An actionable failure. Never a silent fallback to lexical or zero vectors.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct InferenceError {
    code: ErrorCode,
    message: String,
}

impl InferenceError {
    /// Builds an error with an actionable, user-presentable message.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// The stable classification of this failure.
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        self.code
    }

    /// The actionable message, safe to show in the UI.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Serialize for InferenceError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("InferenceError", 2)?;
        state.serialize_field("code", self.code.as_str())?;
        state.serialize_field("message", &self.message)?;
        state.end()
    }
}
