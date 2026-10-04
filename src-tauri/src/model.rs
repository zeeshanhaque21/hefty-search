//! Wire types shared with the frontend. Every struct is camelCase on the wire.

use serde::{Deserialize, Serialize};

/// Result category. Audio/video are declared but not implemented yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Photo,
    Video,
    Audio,
    Document,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MediaKind::Photo => "photo",
            MediaKind::Video => "video",
            MediaKind::Audio => "audio",
            MediaKind::Document => "document",
        }
    }
}

/// How a result was matched. Ordered by how specific the evidence is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchType {
    /// Whole record or path equality.
    Exact,
    /// Distinctive token or prefix hit.
    Prefix,
    /// Substring inside a field.
    Substring,
    /// Typo-tolerant edit distance hit.
    Fuzzy,
    /// Visual vector similarity.
    Visual,
    /// Text vector similarity.
    Semantic,
    /// Recent files / fallback ordering, not a content match.
    Recent,
}

impl MatchType {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchType::Exact => "exact",
            MatchType::Prefix => "prefix",
            MatchType::Substring => "substring",
            MatchType::Fuzzy => "fuzzy",
            MatchType::Visual => "visual",
            MatchType::Semantic => "semantic",
            MatchType::Recent => "recent",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    /// Stable opaque identifier. Result actions resolve against this, never a raw path.
    pub id: String,
    /// Decrypted absolute path, returned only for indexed records.
    pub path: String,
    pub name: String,
    pub kind: MediaKind,
    /// Ranking value in 0..=1. A ranking score, not a calibrated probability.
    pub score: f32,
    pub match_type: MatchType,
    /// Bounded highlight context around the lexical hit, or document/OCR text.
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp_seconds: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub query: String,
    pub results: Vec<SearchResult>,
    pub total: usize,
    /// False whenever the semantic half of hybrid retrieval did not run.
    pub semantic_ready: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSummary {
    pub id: String,
    pub path: String,
    pub file_count: u64,
    /// indexed | scanning | error | removed
    pub status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IndexingStatus {
    Idle,
    Scanning,
    Paused,
    Error,
}

impl IndexingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            IndexingStatus::Idle => "idle",
            IndexingStatus::Scanning => "scanning",
            IndexingStatus::Paused => "paused",
            IndexingStatus::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileIssue {
    pub path: String,
    pub message: String,
    pub action: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexingState {
    pub status: IndexingStatus,
    pub processed: u64,
    pub total: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    pub elapsed_seconds: f64,
    pub files_per_second: f64,
    pub errors: Vec<FileIssue>,
}

impl Default for IndexingState {
    fn default() -> Self {
        Self {
            status: IndexingStatus::Idle,
            processed: 0,
            total: 0,
            current_file: None,
            elapsed_seconds: 0.0,
            files_per_second: 0.0,
            errors: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub ready: bool,
    pub downloading: bool,
    /// 0..=1
    pub progress: f32,
    /// Actionable, empty string when healthy.
    pub message: String,
    /// Whether any model component is still missing on disk.
    pub models_missing: bool,
}

impl Default for ModelStatus {
    fn default() -> Self {
        Self {
            ready: false,
            downloading: false,
            progress: 0.0,
            message: "Models have not been prepared yet. Run Prepare models to enable semantic search."
                .to_string(),
            models_missing: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IndexMode {
    /// Metadata and content extraction only.
    ContentOnly,
    /// Content plus visual/text embeddings.
    ContentAndVectors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeSetting {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: ThemeSetting,
    pub reduce_motion: bool,
    pub backpack_enabled: bool,
    pub index_mode: IndexMode,
    /// Opt-in people search. False until the people lane ships; the UI must show
    /// this as unavailable rather than silently on.
    pub people_search_enabled: bool,
    pub people_search_available: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeSetting::System,
            reduce_motion: false,
            backpack_enabled: true,
            index_mode: IndexMode::ContentOnly,
            people_search_enabled: false,
            people_search_available: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub folders: Vec<FolderSummary>,
    pub indexing: IndexingState,
    pub models: ModelStatus,
    pub settings: Settings,
    pub errors: Vec<FileIssue>,
    /// False while at least one model component is absent, so the UI can label
    /// lexical-only results honestly.
    pub semantic_ready: bool,
}

/// Bounded preview payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPayload {
    pub id: String,
    pub name: String,
    pub kind: MediaKind,
    /// Bounded data URL, or null when the preview is not representable inline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub truncated: bool,
    pub warning: Option<String>,
}

/// Search filters accepted by the `search` command.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub kinds: Option<Vec<MediaKind>>,
    /// newest | oldest | score | name
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_response_field_names_are_camel_case() {
        let r = SearchResponse {
            query: "cat".into(),
            results: vec![],
            total: 0,
            semantic_ready: false,
            warnings: vec!["models missing".into()],
        };
        let v = serde_json::to_value(&r).unwrap();
        assert!(v.get("semanticReady").is_some());
        assert!(v.get("semantic_ready").is_none());
    }

    #[test]
    fn result_omits_absent_optional_fields() {
        let r = SearchResult {
            id: "1".into(),
            path: "/p".into(),
            name: "p".into(),
            kind: MediaKind::Document,
            score: 0.5,
            match_type: MatchType::Exact,
            snippet: String::new(),
            thumbnail_url: None,
            timestamp_seconds: None,
        };
        let v = serde_json::to_value(&r).unwrap();
        assert!(v.get("thumbnailUrl").is_none());
        assert!(v.get("timestampSeconds").is_none());
        assert_eq!(v["matchType"], "exact");
    }

    #[test]
    fn default_settings_report_people_search_unavailable() {
        let s = Settings::default();
        assert!(!s.people_search_enabled);
        assert!(!s.people_search_available);
    }
}
