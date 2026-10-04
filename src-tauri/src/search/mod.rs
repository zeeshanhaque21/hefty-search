//! Search subsystem: lexical retrieval plus hybrid fusion.

pub mod fusion;
pub mod lexical;

use crate::model::{
    iso8601, parse_iso8601, Evidence, MediaKind, SearchQuery, SearchResponse, SortKey,
};
use crate::search::fusion::{
    assemble, rank_text, rank_visual, reciprocal_rank_fusion, MatchMeta, QueryPlan,
};
use crate::search::lexical::LexicalIndex;
use crate::store::{LoadedRecord, RecordState};

/// Similarity floor. Below this a vector match is noise, not evidence.
///
/// Measured against the real SigLIP2 space (`visual-003.jpg`, a photograph of
/// Earth, against the query "a blue planet viewed from space with swirling
/// white clouds"): the correct image scores 0.131 while unrelated geometric
/// fixtures score -0.070 and -0.042. Contrastive image-text embeddings keep
/// absolute cosine far below 1 even for a correct match, so a floor tuned for
/// text models discarded every genuine visual hit. The gap, not the absolute
/// value, carries the signal, so this only rejects clear anti-correlation.
const VISUAL_FLOOR: f32 = 0.02;
/// Text embeddings from the same family do separate more strongly; keep the
/// higher bar here.
const TEXT_FLOOR: f32 = 0.45;

/// The calibrated visual similarity floor, shared with the "similar images"
/// command so both retrieval paths agree on what counts as a match.
pub const VISUAL_MATCH_FLOOR: f32 = VISUAL_FLOOR;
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
    /// id -> wire metadata
    meta: std::collections::HashMap<String, MatchMeta>,
    /// id -> OCR flag, so a hit in OCR text can be labelled honestly.
    ocr: std::collections::HashSet<String>,
}

impl SearchIndex {
    /// Build the in-memory index from records only.
    pub fn build(records: &[LoadedRecord]) -> Self {
        Self::build_with_media(records, &[])
    }

    /// Build the in-memory index including timed media occurrences.
    ///
    /// Each occurrence gets its own id, `{record_id}#{ordinal}`, so two spoken
    /// spans or two sampled frames of the same file remain distinct results with
    /// their own timestamps, and reciprocal rank fusion merges the lanes per
    /// occurrence instead of discarding one. The owning record's own path, name
    /// and kind are carried through, so a result action resolves against the
    /// indexed file rather than an arbitrary path.
    pub fn build_with_media(
        records: &[LoadedRecord],
        occurrences: &[crate::store::LoadedOccurrence],
    ) -> Self {
        let mut rows = Vec::with_capacity(records.len() + occurrences.len());
        let mut visual = Vec::new();
        let mut text = Vec::new();
        let mut meta = std::collections::HashMap::new();
        let mut ocr = std::collections::HashSet::new();

        // Only occurrences of an indexed record are searchable.
        let live: std::collections::HashMap<&str, &LoadedRecord> =
            records.iter().map(|r| (r.id.as_str(), r)).collect();

        for r in records {
            // Quarantined and missing records are not searchable. They are
            // reported separately so they never masquerade as empty results.
            if r.meta.state != RecordState::Indexed {
                continue;
            }
            rows.push((
                r.id.clone(),
                r.secret.name.clone(),
                r.secret.path.clone(),
                r.secret.text.clone(),
                r.secret.ocr,
            ));
            meta.insert(
                r.id.clone(),
                MatchMeta {
                    path: r.secret.path.clone(),
                    name: r.secret.name.clone(),
                    kind: r.meta.kind,
                    timestamp_seconds: r.secret.timestamp_seconds,
                    folder_id: Some(r.meta.folder_id.clone()),
                    size_bytes: Some(r.meta.size_bytes),
                    modified_at: Some(iso8601(r.meta.modified_unix)),
                    thumbnail_url: None,
                    ocr: r.secret.ocr,
                },
            );
            if r.secret.ocr {
                ocr.insert(r.id.clone());
            }
            if let Some(v) = &r.visual {
                visual.push((r.id.clone(), v.clone()));
            }
            if let Some(v) = &r.text_vector {
                text.push((r.id.clone(), v.clone()));
            }
        }

        for occ in occurrences {
            let Some(owner) = live.get(occ.record_id.as_str()) else {
                continue;
            };
            let id = crate::store::Store::occurrence_id(&occ.record_id, occ.ordinal);
            rows.push((
                id.clone(),
                // The name and path fields stay empty so a lexical hit inside a
                // clip cannot be attributed to a filename; the match is proved
                // by the spoken or sampled content only.
                String::new(),
                String::new(),
                occ.secret.text.clone(),
                false,
            ));
            meta.insert(
                id.clone(),
                MatchMeta {
                    path: owner.secret.path.clone(),
                    name: owner.secret.name.clone(),
                    kind: owner.meta.kind,
                    timestamp_seconds: Some(occ.start_seconds),
                    folder_id: Some(owner.meta.folder_id.clone()),
                    size_bytes: Some(owner.meta.size_bytes),
                    modified_at: Some(iso8601(owner.meta.modified_unix)),
                    thumbnail_url: None,
                    ocr: false,
                },
            );
            if let Some(v) = &occ.secret.visual {
                visual.push((id.clone(), v.clone()));
            }
            if let Some(v) = &occ.secret.text_vector {
                text.push((id.clone(), v.clone()));
            }
        }

        Self {
            lexical: LexicalIndex::build(&rows),
            visual,
            text,
            meta,
            ocr,
        }
    }

    pub fn len(&self) -> usize {
        self.lexical.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lexical.is_empty()
    }

    pub fn lookup(&self, id: &str) -> Option<MatchMeta> {
        let mut m = self.meta.get(id)?.clone();
        m.ocr = self.ocr.contains(id);
        Some(m)
    }

    /// Whether this index holds any visual vectors, i.e. whether a visual
    /// query can match anything at all.
    pub fn has_visual_vectors(&self) -> bool {
        !self.visual.is_empty()
    }

    pub fn has_text_vectors(&self) -> bool {
        !self.text.is_empty()
    }

    /// Iterate the visual-space vectors, for image-to-image search.
    pub fn visual_pairs(&self) -> impl Iterator<Item = (&str, &[f32])> {
        self.visual
            .iter()
            .map(|(id, v)| (id.as_str(), v.as_slice()))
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
        let trimmed = q.query.trim().to_string();
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let offset = q.offset.unwrap_or(0);

        if trimmed.is_empty() {
            // An empty query lists recent items rather than pretending to search.
            // Filters, the date window, sorting and paging all still apply, so
            // the empty-query state honours the same controls as a real query.
            let candidates = self.apply_filters(self.recent(MAX_LIMIT), q);
            let dated = self.apply_date_window(candidates, q);
            let total = dated.len();
            let paged = paginate(dated, offset, limit);
            let mut response = assemble(&trimmed, paged, &|id| self.lookup(id), plan, total);
            self.apply_sort(&mut response, q);
            return response;
        }

        let mut sources = Vec::new();

        let lexical_hits = self.lexical.search(&trimmed);
        if !lexical_hits.is_empty() {
            sources.push(
                lexical_hits
                    .into_iter()
                    .map(|h| {
                        let snippet = self.lexical.snippet_for(&h.id, &trimmed);
                        fusion::Candidate {
                            id: h.id,
                            score: h.score,
                            evidence: h.evidence,
                            snippet,
                        }
                    })
                    .collect::<Vec<_>>(),
            );
        }

        // Vector spaces are only consulted when the models actually ran, and a
        // visual query is pointless when the library holds no visual vectors.
        if plan.semantic_ready {
            if let Some(qv) = &plan.visual {
                if !self.visual.is_empty() {
                    let hits = rank_visual(&self.visual, qv, VISUAL_FLOOR);
                    if !hits.is_empty() {
                        sources.push(hits);
                    }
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

        // Date filtering happens before paging so `total` reflects the window.
        let dated = self.apply_date_window(filtered, q);
        let total = dated.len();
        let paged = paginate(dated, offset, limit);
        let mut response = assemble(&trimmed, paged, &|id| self.lookup(id), plan, total);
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
                let Some(m) = self.lookup(&c.id) else {
                    return false;
                };
                if let Some(kind) = q.kind {
                    if m.kind != kind {
                        return false;
                    }
                }
                if let Some(folder) = &q.folder_id {
                    // Matched against the stored folder id, not a re-walk of
                    // the path, so a filter cannot widen the selected roots.
                    if m.folder_id.as_deref() != Some(folder.as_str()) {
                        return false;
                    }
                }
                true
            })
            .collect()
    }

    /// Inclusive lower bound, exclusive upper bound, per `SearchRequest`.
    ///
    /// An unparseable bound is ignored rather than failing the query, so a
    /// malformed date from the UI cannot block all results.
    fn apply_date_window(
        &self,
        candidates: Vec<fusion::Candidate>,
        q: &SearchQuery,
    ) -> Vec<fusion::Candidate> {
        if q.date_from.is_none() && q.date_to.is_none() {
            return candidates;
        }
        let from = q.date_from.as_deref().and_then(parse_iso8601);
        let to = q.date_to.as_deref().and_then(parse_iso8601);
        candidates
            .into_iter()
            .filter(|c| {
                let Some(ts) = self.lookup(&c.id).and_then(|m| m.timestamp_seconds) else {
                    // A record with no timestamp cannot satisfy a date window.
                    return false;
                };
                let ts = ts as i64;
                if let Some(f) = from {
                    if ts < f {
                        return false;
                    }
                }
                if let Some(t) = to {
                    if ts >= t {
                        return false;
                    }
                }
                true
            })
            .collect()
    }

    fn apply_sort(&self, response: &mut SearchResponse, q: &SearchQuery) {
        let key = SortKey::parse(q.sort.as_deref());
        match key {
            SortKey::Newest => response.results.sort_by(|a, b| {
                b.timestamp_seconds
                    .partial_cmp(&a.timestamp_seconds)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.id.cmp(&b.id))
            }),
            SortKey::Oldest => response.results.sort_by(|a, b| {
                a.timestamp_seconds
                    .partial_cmp(&b.timestamp_seconds)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.id.cmp(&b.id))
            }),
            SortKey::Name => response.results.sort_by_key(|r| r.name.to_lowercase()),
            // Relevance keeps the fused rank order that `search` produced.
            SortKey::Relevance => {}
        }
    }

    /// Most recent indexed records, for the empty-query state.
    fn recent(&self, limit: usize) -> Vec<fusion::Candidate> {
        let mut rows: Vec<fusion::Candidate> = self
            .meta
            .keys()
            .filter_map(|id| {
                let m = self.lookup(id)?;
                Some(fusion::Candidate {
                    id: id.clone(),
                    score: 0.0,
                    evidence: Evidence::Recent,
                    snippet: m.name,
                })
            })
            .collect();
        // Newest first, then by id so equal timestamps order deterministically.
        rows.sort_by(|a, b| {
            let ta = self.lookup(&a.id).and_then(|m| m.timestamp_seconds);
            let tb = self.lookup(&b.id).and_then(|m| m.timestamp_seconds);
            tb.partial_cmp(&ta)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
        });
        rows.truncate(limit);
        rows
    }
}

/// Slice a ranked candidate list without letting `offset + limit` overflow.
fn paginate(
    candidates: Vec<fusion::Candidate>,
    offset: usize,
    limit: usize,
) -> Vec<fusion::Candidate> {
    candidates.into_iter().skip(offset).take(limit).collect()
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

/// Best-effort MIME type from the stored extension, for the preview header.
pub fn mime_for(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "tif" | "tiff" => "image/tiff",
        "gif" => "image/gif",
        "heic" | "heif" => "image/heic",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "rtf" => "application/rtf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "epub" => "application/epub+zip",
        _ => "application/octet-stream",
    }
}

/// Media kinds, for callers that need to iterate them.
pub const KINDS: [MediaKind; 4] = [
    MediaKind::Photo,
    MediaKind::Video,
    MediaKind::Audio,
    MediaKind::Document,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{RecordMeta, RecordSecret};

    fn rec(id: &str, name: &str, path: &str, text: &str, ts: Option<f64>) -> LoadedRecord {
        LoadedRecord {
            id: id.into(),
            meta: RecordMeta {
                kind: MediaKind::Document,
                state: RecordState::Indexed,
                size_bytes: 10,
                modified_unix: 1_700_000_000,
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
                warning: None,
            },
            visual: None,
            text_vector: None,
        }
    }

    /// A record whose kind is Photo, so kind filters have something to select.
    fn photo_rec(id: &str, name: &str, path: &str, text: &str, ts: Option<f64>) -> LoadedRecord {
        let mut r = rec(id, name, path, text, ts);
        r.meta.kind = MediaKind::Photo;
        r
    }

    fn idx() -> SearchIndex {
        SearchIndex::build(&[
            rec(
                "r1",
                "invoice-4471.pdf",
                "/docs/invoice-4471.pdf",
                "ACME invoice 4471 total 129.50",
                Some(100.0),
            ),
            photo_rec(
                "r2",
                "screenshot.png",
                "/shots/screenshot.png",
                "NullPointerException at line 42",
                Some(200.0),
            ),
            rec(
                "r3",
                "notes.md",
                "/notes.md",
                "groceries milk bread",
                Some(50.0),
            ),
        ])
    }

    fn plan_ready() -> QueryPlan {
        QueryPlan {
            visual: None,
            text: None,
            semantic_ready: true,
            warnings: vec![],
        }
    }

    fn plan_missing() -> QueryPlan {
        QueryPlan {
            visual: None,
            text: None,
            semantic_ready: false,
            warnings: vec!["Models are missing; results are lexical only.".into()],
        }
    }

    fn q(query: &str) -> SearchQuery {
        SearchQuery {
            query: query.into(),
            ..Default::default()
        }
    }

    #[test]
    fn semantic_ready_without_matching_vectors_leaves_lexical_results_intact() {
        // A ready-but-empty vector store must not blank out lexical hits: the
        // response still answers, and still says which half did the work.
        let plan = plan_ready();
        let r = idx().search(&q("invoice"), &plan);
        assert_eq!(r.results.len(), 1);
        assert!(
            r.semantic_ready,
            "the plan reported ready, so the flag must follow"
        );
        assert_eq!(r.results[0].match_type, crate::model::MatchType::Filename);
    }

    #[test]
    fn lexical_query_finds_the_right_document() {
        let r = idx().search(&q("invoice"), &plan_missing());
        assert!(!r.results.is_empty());
        assert_eq!(r.results[0].name, "invoice-4471.pdf");
        assert_eq!(r.results[0].match_type, crate::model::MatchType::Filename);
        assert!(!r.semantic_ready, "no models, so semantic must be false");
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn empty_query_lists_recent_items_newest_first() {
        let r = idx().search(&q(""), &plan_missing());
        assert_eq!(r.results.len(), 3);
        assert_eq!(r.results[0].name, "screenshot.png");
        assert!(r
            .results
            .iter()
            .all(|x| x.match_type == crate::model::MatchType::Lexical));
    }

    #[test]
    fn kind_filter_is_applied() {
        let r = idx().search(
            &SearchQuery {
                query: String::new(),
                kind: Some(MediaKind::Photo),
                ..Default::default()
            },
            &plan_missing(),
        );
        assert_eq!(r.results.len(), 1);
        assert_eq!(r.results[0].name, "screenshot.png");
    }

    #[test]
    fn folder_filter_uses_the_stored_folder_id() {
        let mut bad = q("");
        bad.folder_id = Some("other".into());
        assert!(idx().search(&bad, &plan_missing()).results.is_empty());
        let mut good = q("");
        good.folder_id = Some("f1".into());
        assert_eq!(idx().search(&good, &plan_missing()).results.len(), 3);
    }

    #[test]
    fn limit_and_offset_paginate_without_overflow() {
        let all = idx().search(&q(""), &plan_missing());
        assert_eq!(all.total, 3);
        let page = idx().search(
            &SearchQuery {
                query: String::new(),
                limit: Some(1),
                offset: Some(1),
                ..Default::default()
            },
            &plan_missing(),
        );
        assert_eq!(page.results.len(), 1);
        assert_eq!(page.total, 3, "total reflects the window, not the page");
        assert_ne!(page.results[0].id, all.results[0].id);
        // A huge offset must not panic.
        let past = idx().search(
            &SearchQuery {
                query: String::new(),
                offset: Some(usize::MAX),
                ..Default::default()
            },
            &plan_missing(),
        );
        assert!(past.results.is_empty());
    }

    #[test]
    fn limit_is_clamped_to_a_sane_maximum() {
        let huge = idx().search(
            &SearchQuery {
                query: String::new(),
                limit: Some(999_999),
                ..Default::default()
            },
            &plan_missing(),
        );
        assert!(huge.results.len() <= MAX_LIMIT);
    }

    #[test]
    fn date_window_filters_inclusively_on_the_lower_bound() {
        // Timestamps are 50, 100 and 200 seconds since the epoch.
        let mut win = q("");
        win.date_from = Some("1970-01-01T00:01:40Z".into()); // == 100
        win.date_to = Some("1970-01-01T00:03:20Z".into()); // == 200, exclusive
        let r = idx().search(&win, &plan_missing());
        // Only the 100s record falls in [100, 200).
        assert_eq!(
            r.results.len(),
            1,
            "got {:?}",
            r.results.iter().map(|x| &x.name).collect::<Vec<_>>()
        );
        assert_eq!(r.results[0].name, "invoice-4471.pdf");
    }

    #[test]
    fn an_unparseable_date_bound_is_ignored_not_fatal() {
        let mut win = q("");
        win.date_from = Some("garbage".into());
        let r = idx().search(&win, &plan_missing());
        assert_eq!(r.results.len(), 3, "a bad bound must not empty the results");
    }

    #[test]
    fn sort_by_name_and_newest_are_applied() {
        let by_name = idx().search(
            &SearchQuery {
                query: String::new(),
                sort: Some("name".into()),
                ..Default::default()
            },
            &plan_missing(),
        );
        assert_eq!(by_name.results[0].name, "invoice-4471.pdf");
        let by_newest = idx().search(
            &SearchQuery {
                query: String::new(),
                sort: Some("newest".into()),
                ..Default::default()
            },
            &plan_missing(),
        );
        assert_eq!(by_newest.results[0].name, "screenshot.png");
    }

    #[test]
    fn quarantined_records_are_excluded_from_results() {
        let mut bad = rec("bad", "corrupt.pdf", "/docs/corrupt.pdf", "secret", None);
        bad.meta.state = RecordState::Quarantined;
        let ix = SearchIndex::build(&[rec("ok", "fine.txt", "/fine.txt", "content", None), bad]);
        assert_eq!(ix.len(), 1);
        assert!(ix.search(&q("corrupt"), &plan_missing()).results.is_empty());
    }

    #[test]
    fn missing_records_are_excluded_too() {
        let mut gone = rec("gone", "deleted.txt", "/deleted.txt", "content", None);
        gone.meta.state = RecordState::Missing;
        let ix = SearchIndex::build(&[rec("ok", "fine.txt", "/fine.txt", "content", None), gone]);
        assert_eq!(ix.len(), 1);
    }

    #[test]
    fn visual_query_ranks_semantically_when_vectors_exist() {
        let mut photo = photo_rec("p1", "IMG_0001.jpg", "/photos/IMG_0001.jpg", "", None);
        photo.meta.kind = MediaKind::Photo;
        photo.visual = Some(vec![1.0, 0.0, 0.0]);
        let mut other = photo_rec("p2", "IMG_0002.jpg", "/photos/IMG_0002.jpg", "", None);
        other.meta.kind = MediaKind::Photo;
        other.visual = Some(vec![0.0, 1.0, 0.0]);

        let ix = SearchIndex::build(&[photo, other]);
        let plan = QueryPlan {
            visual: Some(vec![1.0, 0.0, 0.0]),
            text: None,
            semantic_ready: true,
            warnings: vec![],
        };
        let r = ix.search(&q("a sandy beach at sunset"), &plan);
        assert!(r.semantic_ready);
        assert!(!r.results.is_empty());
        assert_eq!(r.results[0].name, "IMG_0001.jpg");
        assert_eq!(r.results[0].match_type, crate::model::MatchType::Semantic);
    }

    #[test]
    fn semantic_ready_without_vectors_returns_no_visual_hits() {
        let plan = QueryPlan {
            visual: Some(vec![1.0, 0.0]),
            text: None,
            semantic_ready: true,
            warnings: vec![],
        };
        assert!(idx().search(&q("beach"), &plan).results.is_empty());
    }

    #[test]
    fn a_hit_in_ocr_text_is_labelled_ocr() {
        let mut shot = photo_rec(
            "s1",
            "Screenshot.png",
            "/shots/Screenshot.png",
            "Total due 129.50",
            None,
        );
        shot.secret.ocr = true;
        let ix = SearchIndex::build(&[shot]);
        let r = ix.search(&q("129.50"), &plan_missing());
        assert_eq!(r.results.len(), 1);
        assert_eq!(r.results[0].match_type, crate::model::MatchType::Ocr);
    }

    #[test]
    fn results_carry_the_frontend_optional_fields() {
        let r = idx().search(&q("invoice"), &plan_missing());
        let first = &r.results[0];
        assert_eq!(first.folder_id.as_deref(), Some("f1"));
        assert_eq!(first.size_bytes, Some(10));
        assert!(first.modified_at.as_deref().unwrap().ends_with('Z'));
        let v = serde_json::to_value(first).unwrap();
        assert!(v.get("modifiedAt").is_some());
        assert!(v.get("folderId").is_some());
    }

    #[test]
    fn snippet_is_populated_for_lexical_hits() {
        assert!(!idx().search(&q("invoice"), &plan_missing()).results[0]
            .snippet
            .is_empty());
    }

    #[test]
    fn query_is_echoed_trimmed() {
        let r = idx().search(&q("  Invoice 4471  "), &plan_missing());
        assert_eq!(r.query, "Invoice 4471");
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
    fn mime_types_cover_the_indexed_formats() {
        assert_eq!(mime_for("pdf"), "application/pdf");
        assert_eq!(mime_for("png"), "image/png");
        assert_eq!(
            mime_for("docx"),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );
        assert_eq!(mime_for("weird"), "application/octet-stream");
    }
}
