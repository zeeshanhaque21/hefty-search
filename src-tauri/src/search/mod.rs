//! Search subsystem: lexical retrieval plus hybrid fusion.

pub mod fusion;
pub mod lexical;

use crate::error::Result;
use crate::model::{SearchQuery, SearchResponse};
use crate::search::fusion::{QueryPlan, assemble, rank_text, rank_visual, reciprocal_rank_fusion};
use crate::search::lexical::LexicalIndex;
use crate::store::LoadedRecord;

/// Similarity floor. Below this a vector match is noise, not evidence.
const VISUAL_FLOOR: f32 = 0.25;
const TEXT_FLOOR: f32 = 0.45;
/// Default and maximum number of results returned.
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 500;

/// Everything search needs, already decrypted.
pub struct SearchIndex {
    lexical: LexicalIndex,
    /// (id, vector) for the visual space.
    visual: Vec<(String, Vec<f32>)>,
    /// (id, vector) for the text space.
    text: Vec<(String, Vec<f32>)>,
    /// id -> lookup tuple
    meta: std::collections::HashMap<String, (String, String, crate::model::MediaKind, Option<f64>)>,
}

/// Number of records whose text was OCR'd, surfaced so the UI can label them.
#[derive(Debug, Clone, Copy, Default)]
pub struct ContentStats {
    pub ocr_records: usize,
    pub documents: usize,
    pub photos: usize,
}

impl SearchIndex {
    /// Build the in-memory index. Called on open and after each scan batch.
    pub fn build(records: &[LoadedRecord]) -> Self {
        let mut rows = Vec::with_capacity(records.len());
        let mut visual = Vec::new();
        let mut text = Vec::new();
        let mut meta = std::collections::HashMap::new();

        for r in records {
            // Quarantined and missing records are not searchable. They are
            // reported separately so they never masquerade as empty results.
            if r.meta.state != crate::store::RecordState::Indexed {
                continue;
            }
            rows.push((
                r.id.clone(),
                r.secret.name.clone(),
                r.secret.path.clone(),
                r.secret.text.clone(),
                r.secret.ocr.to_string(),
            ));
            meta.insert(
                r.id.clone(),
                (
                    r.secret.path.clone(),
                    r.secret.name.clone(),
                    r.meta.kind,
                    r.secret.timestamp_seconds,
                ),
            );
            if let Some(v) = &r.visual {
                visual.push((r.id.clone(), v.clone()));
            }
            if let Some(v) = &r.text_vector {
                text.push((r.id.clone(), v.clone()));
            }
        }

        Self {
            lexical: LexicalIndex::build(&rows),
            visual,
            text,
            meta,
        }
    }

    pub fn len(&self) -> usize {
        self.lexical.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lexical.is_empty()
    }

    pub fn lookup(&self, id: &str) -> Option<&(String, String, crate::model::MediaKind, Option<f64>)> {
        self.meta.get(id)
    }

    /// Whether this index holds any visual vectors, i.e. semantic search is
    /// possible at all for the current library.
    pub fn has_visual_vectors(&self) -> bool {
        !self.visual.is_empty()
    }

    pub fn has_text_vectors(&self) -> bool {
        !self.text.is_empty()
    }

    /// Iterate the visual-space vectors, for image-to-image search.
    pub fn visual_pairs(&self) -> impl Iterator<Item = (&str, &[f32])> {
        self.visual.iter().map(|(id, v)| (id.as_str(), v.as_slice()))
    }

    /// Iterate the text-space vectors.
    pub fn text_pairs(&self) -> impl Iterator<Item = (&str, &[f32])> {
        self.text.iter().map(|(id, v)| (id.as_str(), v.as_slice()))
    }

    /// Run a hybrid query.
    ///
    /// `plan` carries whatever vectors the inference layer could produce. When
    /// it is not `semantic_ready`, the vector half is skipped entirely and the
    /// response says so.
    pub fn search(&self, q: &SearchQuery, plan: &QueryPlan) -> SearchResponse {
        let trimmed = q.query.trim();
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

        if trimmed.is_empty() {
            // An empty query lists recent items rather than pretending to search.
            let recent = self.recent(limit);
            let filtered = self.apply_filters(recent, q);
            return assemble(trimmed, filtered, &|id| self.lookup(id).cloned(), plan, filtered.len());
        }

        let mut sources = Vec::new();

        // Lexical: tokens from name/path/text.
        let lexical_hits = self.lexical.search(trimmed);
        if !lexical_hits.is_empty() {
            sources.push(
                lexical_hits
                    .into_iter()
                    .map(|h| {
                        let snippet = self.lexical.snippet_for(&h.id, trimmed);
                        fusion::Candidate { id: h.id, score: h.score, match_type: h.match_type, snippet }
                    })
                    .collect::<Vec<_>>(),
            );
        }

        // Visual space, only against records that actually have a visual vector.
        if plan.semantic_ready {
            if let Some(qv) = &plan.visual {
                let hits = rank_visual(&self.visual, qv, VISUAL_FLOOR);
                if !hits.is_empty() {
                    sources.push(hits);
                }
            }
            if let Some(qv) = &plan.text {
                let hits = rank_text(&self.text, qv, TEXT_FLOOR);
                if !hits.is_empty() {
                    sources.push(hits);
                }
            }
        }

        let fused = if sources.is_empty() {
            Vec::new()
        } else {
            reciprocal_rank_fusion(&sources)
        };

        let filtered = self.apply_filters(fused, q);
        let total = filtered.len();
        let mut response = assemble(trimmed, filtered, &|id| self.lookup(id).cloned(), plan, total);
        response.results.truncate(limit);
        self.apply_sort(&mut response, q);
        response
    }

    fn apply_filters(
        &self,
        candidates: Vec<fusion::Candidate>,
        q: &SearchQuery,
    ) -> Vec<fusion::Candidate> {
        candidates
            .into_iter()
            .filter(|c| {
                let Some((path, _, kind, _)) = self.lookup(&c.id) else { return false };
                if let Some(kinds) = &q.kinds {
                    if !kinds.contains(kind) {
                        return false;
                    }
                }
                if let Some(folder) = &q.folder_id {
                    // A folder filter matches by containment, which is checked
                    // against the stored path rather than re-walking the disk.
                    if !path.contains(folder) {
                        return false;
                    }
                }
                true
            })
            .collect()
    }

    fn apply_sort(&self, response: &mut SearchResponse, q: &SearchQuery) {
        match q.sort.as_deref() {
            Some("newest") => response.results.sort_by(|a, b| {
                b.timestamp_seconds.partial_cmp(&a.timestamp_seconds).unwrap_or(std::cmp::Ordering::Equal)
            }),
            Some("oldest") => response.results.sort_by(|a, b| {
                a.timestamp_seconds.partial_cmp(&b.timestamp_seconds).unwrap_or(std::cmp::Ordering::Equal)
            }),
            Some("name") => response.results.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            // Default: keep fused rank order, which `search` already produced.
            _ => {}
        }
    }

    /// Most recent indexed records, for the empty-query state.
    fn recent(&self, limit: usize) -> Vec<fusion::Candidate> {
        let mut rows: Vec<fusion::Candidate> = self
            .meta
            .iter()
            .map(|(id, (_, name, _, ts))| fusion::Candidate {
                id: id.clone(),
                score: ts.unwrap_or(0.0).clamp(0.0, 1.0) as f32,
                match_type: crate::model::MatchType::Recent,
                snippet: name.clone(),
            })
            .collect();
        rows.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        rows.truncate(limit * 2);
        rows
    }

    pub fn stats(&self, records: &[LoadedRecord]) -> ContentStats {
        let mut s = ContentStats::default();
        for r in records {
            if r.meta.state != crate::store::RecordState::Indexed {
                continue;
            }
            if r.secret.ocr {
                s.ocr_records += 1;
            }
            match r.meta.kind {
                crate::model::MediaKind::Document => s.documents += 1,
                crate::model::MediaKind::Photo => s.photos += 1,
                _ => {}
            }
        }
        s
    }
}

/// Bounded previews only; text is capped so a huge document cannot be shipped
/// to the renderer wholesale.
pub const PREVIEW_TEXT_LIMIT: usize = 8_000;

pub fn preview_text(text: &str) -> (String, bool) {
    if text.chars().count() <= PREVIEW_TEXT_LIMIT {
        return (text.to_string(), false);
    }
    (text.chars().take(PREVIEW_TEXT_LIMIT).collect(), true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MediaKind;
    use crate::store::{RecordMeta, RecordSecret, RecordState};

    fn rec(id: &str, name: &str, path: &str, text: &str, ts: Option<f64>) -> LoadedRecord {
        LoadedRecord {
            id: id.into(),
            meta: RecordMeta {
                kind: MediaKind::Document,
                state: RecordState::Indexed,
                size_bytes: 10,
                modified_unix: 0,
                folder_id: "f1".into(),
            },
            secret: RecordSecret {
                path: path.into(),
                name: name.into(),
                extension: "txt".into(),
                text: text.into(),
                width: None,
                height: None,
                timestamp_seconds: ts,
                ocr: false,
            },
            visual: None,
            text_vector: None,
        }
    }

    fn idx() -> SearchIndex {
        SearchIndex::build(&[
            rec("r1", "invoice-4471.pdf", "/docs/invoice-4471.pdf", "ACME invoice 4471 total 129.50", Some(100.0)),
            rec("r2", "screenshot.png", "/shots/screenshot.png", "NullPointerException at line 42", Some(200.0)),
            rec("r3", "notes.md", "/notes.md", "groceries milk bread", Some(50.0)),
        ])
    }

    fn plan_ready() -> QueryPlan {
        QueryPlan { visual: None, text: None, semantic_ready: true, warnings: vec![] }
    }

    fn plan_missing() -> QueryPlan {
        QueryPlan {
            visual: None,
            text: None,
            semantic_ready: false,
            warnings: vec!["Models are missing; results are lexical only.".into()],
        }
    }

    #[test]
    fn lexical_query_finds_the_right_document() {
        let r = idx().search(&SearchQuery { query: "invoice".into(), ..Default::default() }, &plan_missing());
        assert!(!r.results.is_empty());
        assert_eq!(r.results[0].name, "invoice-4471.pdf");
        assert!(!r.semantic_ready);
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn empty_query_lists_recent_items_labelled_recent() {
        let r = idx().search(&SearchQuery::default(), &plan_missing());
        assert_eq!(r.results.len(), 3);
        assert_eq!(r.results[0].name, "screenshot.png", "newest first");
        assert!(r.results.iter().all(|x| x.match_type == crate::model::MatchType::Recent));
    }

    #[test]
    fn kind_filter_is_applied() {
        let mut q = SearchQuery { query: String::new(), ..Default::default() };
        q.kinds = Some(vec![MediaKind::Photo]);
        let r = idx().search(&q, &plan_missing());
        assert_eq!(r.results.len(), 1);
        assert_eq!(r.results[0].name, "screenshot.png");
    }

    #[test]
    fn limit_is_clamped_and_respected() {
        let r = idx().search(&SearchQuery { query: String::new(), limit: Some(1), ..Default::default() }, &plan_missing());
        assert_eq!(r.results.len(), 1);
        let huge = idx().search(&SearchQuery { query: String::new(), limit: Some(99999), ..Default::default() }, &plan_missing());
        assert!(huge.results.len() <= MAX_LIMIT);
    }

    #[test]
    fn total_reflects_matches_before_truncation() {
        let r = idx().search(&SearchQuery { query: String::new(), limit: Some(1), ..Default::default() }, &plan_missing());
        assert_eq!(r.total, 3);
        assert_eq!(r.results.len(), 1);
    }

    #[test]
    fn quarantined_records_are_excluded_from_results() {
        let mut bad = rec("bad", "corrupt.pdf", "/docs/corrupt.pdf", "secret", None);
        bad.meta.state = RecordState::Quarantined;
        let ix = SearchIndex::build(&[rec("ok", "fine.txt", "/fine.txt", "content", None), bad]);
        assert_eq!(ix.len(), 1);
        let r = ix.search(&SearchQuery { query: "corrupt".into(), ..Default::default() }, &plan_missing());
        assert!(r.results.is_empty(), "quarantined record must not appear");
    }

    #[test]
    fn visual_query_ranks_semantically_when_vectors_exist() {
        let mut photo = rec("p1", "IMG_0001.jpg", "/photos/IMG_0001.jpg", "", None);
        photo.meta.kind = MediaKind::Photo;
        photo.visual = Some(vec![1.0, 0.0, 0.0]);
        let mut other = rec("p2", "IMG_0002.jpg", "/photos/IMG_0002.jpg", "", None);
        other.meta.kind = MediaKind::Photo;
        other.visual = Some(vec![0.0, 1.0, 0.0]);

        let ix = SearchIndex::build(&[photo, other]);
        // A visual query with no lexical overlap still returns the right photo.
        let plan = QueryPlan { visual: Some(vec![1.0, 0.0, 0.0]), text: None, semantic_ready: true, warnings: vec![] };
        let r = ix.search(&SearchQuery { query: "a sandy beach at sunset".into(), ..Default::default() }, &plan);
        assert!(r.semantic_ready);
        assert!(!r.results.is_empty());
        assert_eq!(r.results[0].name, "IMG_0001.jpg");
        assert_eq!(r.results[0].match_type, crate::model::MatchType::Visual);
    }

    #[test]
    fn semantic_ready_true_without_vectors_returns_no_visual_hits() {
        // Documents only, no visual vectors: a visual query cannot match, and the
        // response must not claim otherwise.
        let plan = QueryPlan { visual: Some(vec![1.0, 0.0]), text: None, semantic_ready: true, warnings: vec![] };
        let r = idx().search(&SearchQuery { query: "beach".into(), ..Default::default() }, &plan);
        assert!(r.results.is_empty());
    }

    #[test]
    fn snippet_is_populated_for_lexical_hits() {
        let r = idx().search(&SearchQuery { query: "invoice".into(), ..Default::default() }, &plan_missing());
        assert!(!r.results[0].snippet.is_empty());
    }

    #[test]
    fn sort_by_name_is_applied() {
        let r = idx().search(
            &SearchQuery { query: String::new(), sort: Some("name".into()), ..Default::default() },
            &plan_missing(),
        );
        assert_eq!(r.results[0].name, "invoice-4471.pdf");
    }

    #[test]
    fn preview_text_is_bounded() {
        let long = "x".repeat(PREVIEW_TEXT_LIMIT + 500);
        let (t, truncated) = preview_text(&long);
        assert_eq!(t.chars().count(), PREVIEW_TEXT_LIMIT);
        assert!(truncated);
        let (t2, tr2) = preview_text("short");
        assert_eq!(t2, "short");
        assert!(!tr2);
    }

    #[test]
    fn query_is_echoed_verbatim() {
        let q = SearchQuery { query: "  Invoice 4471 ".into(), ..Default::default() };
        let r = idx().search(&q, &plan_missing());
        assert_eq!(r.query, "Invoice 4471");
    }
}
