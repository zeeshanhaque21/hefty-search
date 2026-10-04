//! Wire types shared with the frontend. Every struct is camelCase on the wire.
//!
//! These shapes are pinned to `src/lib/types.ts`, which is the consuming side of
//! the IPC boundary. Where docs/CONTRACTS.md and that file disagree, the file
//! wins and the divergence is reported to the coordinator rather than silently
//! papered over. The differences are noted on each affected type.

use serde::{Deserialize, Serialize};

/// Result category. Matches the frontend's `FileKind` union exactly.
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

/// How a result matched.
///
/// Pinned to the frontend's five-value union: `semantic | lexical | ocr |
/// filename | mixed`. The backend keeps finer-grained evidence internally and
/// maps down to these, so precision is not lost inside the process while the
/// wire stays exactly what the UI can render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchType {
    /// Visual or text vector similarity.
    Semantic,
    /// Token, prefix, substring or typo-tolerant hit on stored text.
    Lexical,
    /// The hit came from OCR text.
    Ocr,
    /// The hit came from the file or folder name.
    Filename,
    /// More than one retrieval mode contributed.
    Mixed,
}

impl MatchType {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchType::Semantic => "semantic",
            MatchType::Lexical => "lexical",
            MatchType::Ocr => "ocr",
            MatchType::Filename => "filename",
            MatchType::Mixed => "mixed",
        }
    }
}

/// Fine-grained match evidence, kept inside the backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Evidence {
    /// Whole-token hit in the name.
    ExactName,
    /// Whole-token hit in the path or body text.
    ExactText,
    Prefix,
    Fuzzy,
    /// Hit landed in OCR-derived text.
    Ocr,
    Visual,
    TextVector,
    /// Recency fallback, not a content match.
    Recent,
    /// Two or more different retrieval modes agreed on this record.
    MixedRetrieval,
}

impl Evidence {
    /// Map internal evidence onto the five-value wire union.
    ///
    /// `Recent` is a recency listing rather than a content match, so it is
    /// reported as `lexical`: it is ordered from stored metadata and carries no
    /// semantic claim.
    pub fn to_match_type(self) -> MatchType {
        match self {
            Evidence::Visual | Evidence::TextVector => MatchType::Semantic,
            Evidence::Ocr => MatchType::Ocr,
            Evidence::ExactName => MatchType::Filename,
            Evidence::MixedRetrieval => MatchType::Mixed,
            Evidence::ExactText | Evidence::Prefix | Evidence::Fuzzy | Evidence::Recent => {
                MatchType::Lexical
            }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    /// Modification time as an ISO-8601 UTC string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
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
    /// pending | indexing | ready | error | unavailable
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IndexingStatus {
    Idle,
    /// A scan is running.
    Running,
    Paused,
    /// A scan finished its pass.
    Completed,
    Error,
}

impl IndexingStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            IndexingStatus::Idle => "idle",
            IndexingStatus::Running => "running",
            IndexingStatus::Paused => "paused",
            IndexingStatus::Completed => "completed",
            IndexingStatus::Error => "error",
        }
    }
}

/// A per-file problem, surfaced instead of swallowed.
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
    /// Rendered by the UI as plain strings, so each entry is pre-composed with
    /// its remediation rather than shipping a structured object it cannot show.
    pub errors: Vec<String>,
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
}

impl Default for ModelStatus {
    fn default() -> Self {
        Self {
            ready: false,
            downloading: false,
            progress: 0.0,
            message:
                "Models have not been prepared yet. Run Prepare models to enable semantic search."
                    .to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IndexingMode {
    /// Re-index on demand.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: ThemeMode,
    /// Note the frontend field is `reducedMotion`, not `reduceMotion`.
    pub reduced_motion: bool,
    pub indexing_mode: IndexingMode,
    pub backpack_enabled: bool,
    /// Opt-in people search. Forced off while unsupported; the UI is told so via
    /// `people_supported` rather than being left to guess.
    pub people_enabled: bool,
    /// False until the people lane ships.
    pub people_supported: bool,
    pub results_per_group: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            reduced_motion: false,
            indexing_mode: IndexingMode::Manual,
            backpack_enabled: true,
            people_enabled: false,
            people_supported: false,
            results_per_group: 50,
        }
    }
}

/// A partial settings update: every field is optional and an omitted field
/// means "leave it alone".
///
/// The frontend sends only what the user changed. Taking a full `Settings`
/// instead would make every toggle carry the entire object, which both widens
/// the race window and lets a stale client value silently overwrite a newer one.
/// Unknown fields are rejected rather than ignored so a misspelled key fails
/// loudly instead of appearing to succeed.
///
/// `people_supported` is a backend-derived capability flag, not a user
/// preference, so it is accepted only to be ignored: it is declared here as an
/// explicit read-only sink rather than left to `deny_unknown_fields`, which
/// documents the policy in the type. The backend always keeps reporting its own
/// value, so a client cannot grant itself a feature that does not exist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub theme: Option<ThemeMode>,
    /// Note the frontend field is `reducedMotion`, not `reduceMotion`.
    pub reduced_motion: Option<bool>,
    pub indexing_mode: Option<IndexingMode>,
    pub backpack_enabled: Option<bool>,
    /// Opt-in people search. Refused while the lane is unimplemented; see
    /// `AppState::update_settings`.
    pub people_enabled: Option<bool>,
    pub results_per_group: Option<usize>,
    /// READ-ONLY. Accepted so a client echoing the full state does not fail,
    /// then ignored: see the type-level note. Never read by `apply`.
    pub people_supported: Option<bool>,
}

impl SettingsPatch {
    /// Apply the patch, returning the full resulting settings.
    ///
    /// `Option::zip`-style merging is used deliberately: a field is replaced
    /// only when it is `Some`, so an explicit `false` is applied while an
    /// omitted field is preserved. A truthiness merge would get this backwards.
    pub fn apply(&self, base: &Settings) -> Settings {
        let mut next = base.clone();
        if let Some(v) = self.theme {
            next.theme = v;
        }
        if let Some(v) = self.reduced_motion {
            next.reduced_motion = v;
        }
        if let Some(v) = self.indexing_mode {
            next.indexing_mode = v;
        }
        if let Some(v) = self.backpack_enabled {
            next.backpack_enabled = v;
        }
        if let Some(v) = self.people_enabled {
            next.people_enabled = v;
        }
        if let Some(v) = self.results_per_group {
            next.results_per_group = v;
        }
        next
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub folders: Vec<FolderSummary>,
    pub indexing: IndexingState,
    pub models: ModelStatus,
    pub settings: Settings,
    pub errors: Vec<String>,
    /// Monotonic publication generation of the searchable corpus.
    ///
    /// The renderer polls this state and watches `indexing.status` for
    /// transitions. A scan that starts and finishes between two polls leaves the
    /// status unchanged, so a completed-to-completed or idle-to-idle change was
    /// invisible and the panel could keep serving a stale corpus with no signal.
    /// This counter makes those changes observable.
    ///
    /// It is a PROCESS-LIFETIME counter, not a persisted global sequence: a
    /// restart may begin again from a lower value. It is not a file mtime, not a
    /// lexical heuristic, and not `semantic_ready`. It advances only when a real
    /// index is published after a successful sealed-store load, never on a plain
    /// poll and never for a settings-only update.
    pub corpus_revision: u64,
}

/// How much preview text is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewTextKind {
    None,
    Text,
    /// Text was present but had to be cut at the backend's bound.
    Partial,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDetail {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPayload {
    pub id: String,
    pub path: String,
    pub name: String,
    pub kind: MediaKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Extracted or OCR text, bounded by the backend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_kind: Option<PreviewTextKind>,
    /// Bounded data URL for the media preview.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_url: Option<String>,
    /// Seek position in seconds for a timed media occurrence, absent for a
    /// whole-file preview. Additive: existing consumers that ignore it are
    /// unaffected, and the field is omitted rather than sent as null.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp_seconds: Option<f64>,
    /// Bounded data URL of the frame this occurrence points at, for a video
    /// occurrence. Absent for a whole-file preview and for audio. Additive and
    /// omitted rather than null, like `timestampSeconds`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Extra user-safe rows, including any per-file warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<PreviewDetail>>,
}

/// Search filters accepted by the `search` command.
///
/// Field names follow `src/lib/types.ts` `SearchRequest`: a single `kind`, a
/// `folderId`, an inclusive/exclusive date window and an `offset`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub kind: Option<MediaKind>,
    /// relevance | newest | oldest | name
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    /// Inclusive ISO-8601 lower bound on modification time.
    #[serde(default)]
    pub date_from: Option<String>,
    /// Exclusive ISO-8601 upper bound on modification time.
    #[serde(default)]
    pub date_to: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

/// Arguments for `image_search`, per `ImageSearchRequest`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSearchQuery {
    /// Absolute path of an explicitly chosen image.
    #[serde(default)]
    pub image_path: Option<String>,
    /// Set when the backend captured the screen itself. Not implemented yet, so
    /// the command reports it rather than silently searching nothing.
    #[serde(default)]
    pub screen_capture: Option<bool>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Sort orders accepted by the `search` command.
///
/// Pinned to the frontend's `SortMode` union. Unknown or absent values fall
/// back to relevance rather than erroring, so a stale UI cannot break search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Relevance,
    Newest,
    Oldest,
    Name,
}

impl SortKey {
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("newest") => SortKey::Newest,
            Some("oldest") => SortKey::Oldest,
            Some("name") => SortKey::Name,
            _ => SortKey::Relevance,
        }
    }
}

/// Format a unix timestamp as an ISO-8601 UTC string.
///
/// Hand-rolled rather than pulling a date library for one conversion; the civil
/// calendar conversion below is the standard days-from-epoch algorithm.
pub fn iso8601(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs_of_day = unix_seconds.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs_of_day / 3600,
        (secs_of_day % 3600) / 60,
        secs_of_day % 60
    )
}

/// Howard Hinnant's days-from-civil inverse, valid across the full i64 range.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Parse an ISO-8601 `YYYY-MM-DD` or full timestamp into unix seconds.
///
/// Returns `None` for anything unparseable, so a malformed filter is treated as
/// "no bound" rather than an error that blocks the whole query.
pub fn parse_iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, time) = match s.split_once(['T', ' ']) {
        Some((d, t)) => (d, t),
        None => (s, ""),
    };
    let mut parts = date.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let mo: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let mut secs = days_from_civil(y, mo as u32, d as u32) * 86_400;
    if !time.is_empty() {
        let t: Vec<&str> = time.trim_end_matches('Z').split(':').collect();
        if let Some(h) = t.first().and_then(|v| v.parse::<i64>().ok()) {
            secs += h * 3600;
        }
        if let Some(mi) = t.get(1).and_then(|v| v.parse::<i64>().ok()) {
            secs += mi * 60;
        }
        if let Some(s) = t.get(2).and_then(|v| v.parse::<i64>().ok()) {
            secs += s;
        }
    }
    Some(secs)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_preserves_omitted_values_and_applies_explicit_false() {
        let base = Settings {
            theme: ThemeMode::Light,
            reduced_motion: true,
            indexing_mode: IndexingMode::Manual,
            backpack_enabled: true,
            results_per_group: 200,
            ..Default::default()
        };
        let next = SettingsPatch {
            theme: Some(ThemeMode::Dark),
            ..Default::default()
        }
        .apply(&base);

        assert_eq!(next.theme, ThemeMode::Dark, "the patched field applies");
        assert!(next.reduced_motion, "an omitted bool keeps its value");
        assert_eq!(
            next.results_per_group, 200,
            "an omitted number keeps its value"
        );

        // An explicit false is a value, not an absence. A truthiness merge
        // would leave this one on.
        let off = SettingsPatch {
            backpack_enabled: Some(false),
            ..Default::default()
        }
        .apply(&base);
        assert!(!off.backpack_enabled, "an explicit false must apply");
        assert_eq!(
            off.theme,
            ThemeMode::Light,
            "and must not disturb other fields"
        );
    }

    #[test]
    fn patch_never_writes_the_read_only_capability() {
        let patch: SettingsPatch =
            serde_json::from_str(r#"{"peopleEnabled":true,"peopleSupported":true}"#).unwrap();
        let next = patch.apply(&Settings::default());
        assert!(
            !next.people_supported,
            "a client must not grant itself the capability flag"
        );
        assert!(
            patch.people_supported.is_some(),
            "the field is accepted, then ignored"
        );
    }

    #[test]
    fn patch_rejects_unknown_and_misspelled_fields() {
        // A typo must fail loudly rather than appear to succeed.
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"reduceMotion":true}"#).is_err());
        assert!(serde_json::from_str::<SettingsPatch>(r#"{"nonsense":1}"#).is_err());
        // The documented camelCase spelling must work.
        assert!(
            serde_json::from_str::<SettingsPatch>(r#"{"reducedMotion":true,"resultsPerGroup":10}"#)
                .is_ok(),
            "reducedMotion is the frontend spelling"
        );
    }

    #[test]
    fn patch_uses_camel_case_wire_names() {
        let p: SettingsPatch = serde_json::from_str(
            r#"{"theme":"dark","reducedMotion":true,"indexingMode":"manual","backpackEnabled":false,"peopleEnabled":true,"resultsPerGroup":25}"#,
        )
        .unwrap();
        assert_eq!(p.reduced_motion, Some(true));
        assert_eq!(p.backpack_enabled, Some(false));
        assert_eq!(p.results_per_group, Some(25));
        let back = serde_json::to_value(&p).unwrap();
        assert!(
            back.get("reducedMotion").is_some(),
            "must serialize as reducedMotion"
        );
    }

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
    fn match_type_serialises_to_the_frontend_union() {
        // The UI's MatchType union has exactly these five values.
        let all = [
            MatchType::Semantic,
            MatchType::Lexical,
            MatchType::Ocr,
            MatchType::Filename,
            MatchType::Mixed,
        ];
        for m in all {
            let v = serde_json::to_value(m).unwrap();
            let s = v.as_str().unwrap();
            assert!(
                ["semantic", "lexical", "ocr", "filename", "mixed"].contains(&s),
                "unexpected matchType {s}"
            );
        }
    }

    #[test]
    fn evidence_maps_onto_the_wire_union() {
        assert_eq!(Evidence::Visual.to_match_type(), MatchType::Semantic);
        assert_eq!(Evidence::TextVector.to_match_type(), MatchType::Semantic);
        assert_eq!(Evidence::Ocr.to_match_type(), MatchType::Ocr);
        assert_eq!(Evidence::ExactName.to_match_type(), MatchType::Filename);
        assert_eq!(Evidence::ExactText.to_match_type(), MatchType::Lexical);
        assert_eq!(Evidence::Prefix.to_match_type(), MatchType::Lexical);
        assert_eq!(Evidence::Fuzzy.to_match_type(), MatchType::Lexical);
        assert_eq!(Evidence::MixedRetrieval.to_match_type(), MatchType::Mixed);
    }

    #[test]
    fn result_omits_absent_optional_fields() {
        let r = SearchResult {
            id: "1".into(),
            path: "/p".into(),
            name: "p".into(),
            kind: MediaKind::Document,
            score: 0.5,
            match_type: MatchType::Lexical,
            snippet: String::new(),
            thumbnail_url: None,
            timestamp_seconds: None,
            folder_id: None,
            size_bytes: None,
            modified_at: None,
        };
        let v = serde_json::to_value(&r).unwrap();
        for absent in [
            "thumbnailUrl",
            "timestampSeconds",
            "folderId",
            "sizeBytes",
            "modifiedAt",
        ] {
            assert!(v.get(absent).is_none(), "{absent} should be omitted");
        }
        assert_eq!(v["matchType"], "lexical");
    }

    #[test]
    fn settings_use_the_frontend_field_names() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        // reducedMotion, not reduceMotion: the UI reads the former.
        assert!(v.get("reducedMotion").is_some());
        assert!(v.get("reduceMotion").is_none());
        assert!(v.get("backpackEnabled").is_some());
        assert!(v.get("indexingMode").is_some());
        assert!(v.get("peopleEnabled").is_some());
        assert!(v.get("resultsPerGroup").is_some());
    }

    #[test]
    fn people_search_reports_itself_unsupported() {
        let s = Settings::default();
        assert!(!s.people_enabled);
        assert!(
            !s.people_supported,
            "the UI must be able to say this is unavailable"
        );
    }

    #[test]
    fn indexing_status_uses_the_frontend_union() {
        for (st, want) in [
            (IndexingStatus::Idle, "idle"),
            (IndexingStatus::Running, "running"),
            (IndexingStatus::Paused, "paused"),
            (IndexingStatus::Completed, "completed"),
            (IndexingStatus::Error, "error"),
        ] {
            assert_eq!(serde_json::to_value(st).unwrap(), serde_json::json!(want));
        }
    }

    #[test]
    fn model_status_has_no_extra_fields() {
        let v = serde_json::to_value(ModelStatus::default()).unwrap();
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 4, "unexpected ModelStatus fields: {keys:?}");
    }

    #[test]
    fn search_query_deserializes_the_frontend_request() {
        let q: SearchQuery = serde_json::from_value(serde_json::json!({
            "query": "invoice",
            "kind": "document",
            "sort": "newest",
            "folderId": "f1",
            "dateFrom": "2026-01-01",
            "dateTo": "2026-12-31",
            "limit": 10,
            "offset": 5
        }))
        .unwrap();
        assert_eq!(q.query, "invoice");
        assert_eq!(q.kind, Some(MediaKind::Document));
        assert_eq!(q.folder_id.as_deref(), Some("f1"));
        assert_eq!(q.limit, Some(10));
        assert_eq!(q.offset, Some(5));
        assert!(q.date_from.is_some() && q.date_to.is_some());
    }

    #[test]
    fn image_search_query_deserializes_the_frontend_request() {
        let q: ImageSearchQuery = serde_json::from_value(serde_json::json!({
            "imagePath": "/tmp/a.png",
            "screenCapture": false,
            "limit": 20
        }))
        .unwrap();
        assert_eq!(q.image_path.as_deref(), Some("/tmp/a.png"));
        assert_eq!(q.limit, Some(20));
    }

    #[test]
    fn iso8601_round_trips_known_instants() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_700_000_000), "2023-11-14T22:13:20Z");
        // A leap day, to catch an off-by-one in the civil conversion.
        assert_eq!(iso8601(1_709_164_800), "2024-02-29T00:00:00Z");
    }

    #[test]
    fn parse_iso8601_handles_dates_and_timestamps() {
        assert_eq!(parse_iso8601("1970-01-01"), Some(0));
        assert_eq!(parse_iso8601("1970-01-01T00:00:01Z"), Some(1));
        assert_eq!(parse_iso8601("2023-11-14"), Some(1_699_920_000));
        assert_eq!(parse_iso8601("2023-11-14T22:13:20Z"), Some(1_700_000_000));
    }

    #[test]
    fn parse_iso8601_rejects_nonsense_without_erroring() {
        for bad in ["", "not-a-date", "2026-13-01", "2026-01-32", "2026"] {
            assert_eq!(parse_iso8601(bad), None, "should reject {bad:?}");
        }
    }

    #[test]
    fn sort_key_parses_the_frontend_union_and_defaults_safely() {
        assert_eq!(SortKey::parse(Some("relevance")), SortKey::Relevance);
        assert_eq!(SortKey::parse(Some("newest")), SortKey::Newest);
        assert_eq!(SortKey::parse(Some("oldest")), SortKey::Oldest);
        assert_eq!(SortKey::parse(Some("name")), SortKey::Name);
        assert_eq!(SortKey::parse(None), SortKey::Relevance);
        assert_eq!(SortKey::parse(Some("nonsense")), SortKey::Relevance);
    }
}
