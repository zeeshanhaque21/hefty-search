//! Hybrid retrieval: lexical + two independent vector spaces, fused with
//! reciprocal rank fusion.
//!
//! Visual and text embeddings live in separate spaces and are never compared
//! across spaces. When models are unavailable the vector half is skipped and
//! `semantic_ready` is false, so the UI never presents lexical hits as proof
//! that semantic search works.

use crate::model::{Evidence, MatchType, MediaKind, SearchResponse, SearchResult};

/// Cosine similarity for L2-normalised vectors.
pub fn cosine(a: &[f32], b: &[f32]) -> Option<f32> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let mut dot = 0f64;
    let mut na = 0f64;
    let mut nb = 0f64;
    for i in 0..a.len() {
        let (x, y) = (f64::from(a[i]), f64::from(b[i]));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na <= f64::from(f32::EPSILON) || nb <= f64::from(f32::EPSILON) {
        return None;
    }
    Some((dot / (na.sqrt() * nb.sqrt())).clamp(-1.0, 1.0) as f32)
}

/// Rank-based fusion constant. 60 is the value from the original RRF paper and
/// is what makes rank, not raw score, dominate across incomparable scales.
const RRF_K: f32 = 60.0;

/// What the caller knows about the query.
#[derive(Debug, Clone, Default)]
pub struct QueryPlan {
    /// Visual query vector, if models are ready.
    pub visual: Option<Vec<f32>>,
    /// Text query vector, if models are ready.
    pub text: Option<Vec<f32>>,
    /// False when neither vector could be produced.
    pub semantic_ready: bool,
    /// Actionable warnings for the UI.
    pub warnings: Vec<String>,
}

/// One candidate before it becomes a wire result.
pub struct Candidate {
    pub id: String,
    pub score: f32,
    pub evidence: Evidence,
    pub snippet: String,
}

/// Fuse ranked candidate lists with reciprocal rank fusion.
///
/// Each source contributes `1/(k + rank)`; a record found by both retrieval
/// modes therefore outranks one found by either alone, without needing the
/// scores to share a scale.
pub fn reciprocal_rank_fusion(sources: &[Vec<Candidate>]) -> Vec<Candidate> {
    let mut acc: std::collections::HashMap<String, (f32, Candidate, Vec<Evidence>)> =
        std::collections::HashMap::new();

    for source in sources {
        for (rank, cand) in source.iter().enumerate() {
            let contribution = 1.0 / (RRF_K + rank as f32 + 1.0);
            let entry = acc.entry(cand.id.clone()).or_insert_with(|| {
                (
                    0.0,
                    Candidate {
                        id: cand.id.clone(),
                        score: 0.0,
                        evidence: cand.evidence,
                        snippet: cand.snippet.clone(),
                    },
                    Vec::new(),
                )
            });
            entry.0 += contribution;
            entry.2.push(cand.evidence);
            // Keep the strongest single piece of evidence for display.
            if cand.evidence < entry.1.evidence {
                entry.1.evidence = cand.evidence;
            }
            if !cand.snippet.is_empty() {
                entry.1.snippet = cand.snippet.clone();
            }
        }
    }

    let mut out: Vec<Candidate> = acc
        .into_values()
        .map(|(fused, mut c, evidences)| {
            // Two sources cannot exceed 2.0; normalise so the wire score stays
            // a 0..1 ranking value.
            c.score = (fused / (2.0 * (1.0 / (RRF_K + 1.0)))).clamp(0.0, 1.0);
            // Agreement between two different retrieval modes is itself
            // evidence, so report it as mixed rather than as one of the parts.
            let distinct: std::collections::HashSet<&Evidence> = evidences.iter().collect();
            if distinct.len() > 1 {
                c.evidence = Evidence::MixedRetrieval;
            }
            c
        })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.cmp(&b.id))
    });
    out
}

/// Rank visual-vector matches above the noise floor.
pub fn rank_visual(records: &[(String, Vec<f32>)], query: &[f32], floor: f32) -> Vec<Candidate> {
    let mut scored: Vec<(String, f32)> = records
        .iter()
        .filter_map(|(id, v)| cosine(query, v).map(|s| (id.clone(), s)))
        .filter(|(_, s)| *s >= floor)
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
        .into_iter()
        .map(|(id, s)| Candidate {
            id,
            score: ((s + 1.0) / 2.0).clamp(0.0, 1.0),
            evidence: Evidence::Visual,
            snippet: String::new(),
        })
        .collect()
}

/// Rank text-vector matches above the noise floor.
pub fn rank_text(records: &[(String, Vec<f32>)], query: &[f32], floor: f32) -> Vec<Candidate> {
    let mut scored: Vec<(String, f32)> = records
        .iter()
        .filter_map(|(id, v)| cosine(query, v).map(|s| (id.clone(), s)))
        .filter(|(_, s)| *s >= floor)
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
        .into_iter()
        .map(|(id, s)| Candidate {
            id,
            score: ((s + 1.0) / 2.0).clamp(0.0, 1.0),
            evidence: Evidence::TextVector,
            snippet: String::new(),
        })
        .collect()
}

/// Everything the wire needs about a matched record.
///
/// Cloned per candidate during assembly, so the index can hand out owned values
/// without holding a borrow across the response build.
#[derive(Debug, Clone)]
pub struct MatchMeta {
    pub path: String,
    pub name: String,
    pub kind: MediaKind,
    pub timestamp_seconds: Option<f64>,
    pub folder_id: Option<String>,
    pub size_bytes: Option<i64>,
    pub modified_at: Option<String>,
    pub thumbnail_url: Option<String>,
    /// True when the matched text came from OCR, so the label is honest.
    pub ocr: bool,
}

/// Assemble the wire response from fused candidates.
pub fn assemble(
    query: &str,
    fused: Vec<Candidate>,
    lookup: &dyn Fn(&str) -> Option<MatchMeta>,
    plan: &QueryPlan,
    total: usize,
) -> SearchResponse {
    let results = fused
        .into_iter()
        .filter_map(|c| {
            let m = lookup(&c.id)?;
            // OCR text is labelled as such rather than presented as document text.
            let match_type = if m.ocr && c.evidence != Evidence::MixedRetrieval {
                MatchType::Ocr
            } else {
                c.evidence.to_match_type()
            };
            Some(SearchResult {
                id: c.id,
                path: m.path,
                name: m.name,
                kind: m.kind,
                score: c.score,
                match_type,
                snippet: c.snippet,
                thumbnail_url: m.thumbnail_url,
                timestamp_seconds: m.timestamp_seconds,
                folder_id: m.folder_id,
                size_bytes: m.size_bytes,
                modified_at: m.modified_at,
            })
        })
        .collect::<Vec<_>>();
    SearchResponse {
        query: query.to_string(),
        total,
        results,
        semantic_ready: plan.semantic_ready,
        warnings: plan.warnings.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, ev: Evidence) -> Candidate {
        Candidate {
            id: id.into(),
            score: 0.5,
            evidence: ev,
            snippet: String::new(),
        }
    }

    #[test]
    fn record_found_by_both_modes_outranks_single_mode() {
        let a = vec![
            c("both", Evidence::ExactName),
            c("lexonly", Evidence::ExactName),
        ];
        let b = vec![c("both", Evidence::Visual)];
        let fused = reciprocal_rank_fusion(&[a, b]);
        assert_eq!(fused[0].id, "both");
        assert!(fused[0].score > fused[1].score);
    }

    #[test]
    fn fused_scores_stay_in_unit_interval() {
        let fused = reciprocal_rank_fusion(&[
            vec![c("a", Evidence::ExactName)],
            vec![c("a", Evidence::Visual)],
        ]);
        for x in &fused {
            assert!(x.score >= 0.0 && x.score <= 1.0, "{}", x.score);
        }
    }

    #[test]
    fn rank_order_is_deterministic_on_ties() {
        let fused = reciprocal_rank_fusion(&[vec![
            c("b", Evidence::ExactName),
            c("a", Evidence::ExactName),
        ]]);
        assert_eq!(fused[0].id, "b");
        let again = reciprocal_rank_fusion(&[vec![
            c("b", Evidence::ExactName),
            c("a", Evidence::ExactName),
        ]]);
        assert_eq!(again[0].id, fused[0].id);
    }

    #[test]
    fn visual_space_never_matches_text_space_records() {
        // A text-space vector must not be compared to a visual query vector.
        let records = vec![("t".to_string(), vec![0.1, 0.9, 0.0])];
        // Different dimensionality: a text-space vector must never be compared
        // against a visual query vector.
        let visual_query = vec![0.9, 0.1];
        assert!(
            rank_visual(&records, &visual_query, 0.0).is_empty(),
            "mismatched dimensions must yield no visual hits"
        );
    }

    #[test]
    fn cosine_is_bounded_and_symmetric() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0];
        assert_eq!(cosine(&a, &a), Some(1.0));
        assert!(cosine(&a, &b).unwrap().abs() < 1e-6);
        assert_eq!(cosine(&a, &b), cosine(&b, &a));
    }

    #[test]
    fn zero_vector_is_rejected_not_nan() {
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 1.0]), None);
    }

    #[test]
    fn mismatched_dimensions_are_rejected() {
        assert_eq!(cosine(&[1.0, 0.0], &[1.0, 0.0, 0.0]), None);
    }

    #[test]
    fn floor_filters_weak_matches() {
        let records = vec![
            ("near".to_string(), vec![1.0, 0.0]),
            ("far".to_string(), vec![0.0, 1.0]),
        ];
        let hits = rank_visual(&records, &[1.0, 0.0], 0.5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "near");
        assert_eq!(hits[0].evidence, Evidence::Visual);
    }

    #[test]
    fn lexical_only_plan_is_not_semantic_ready() {
        let plan = QueryPlan {
            visual: None,
            text: None,
            semantic_ready: false,
            warnings: vec!["models missing".into()],
        };
        let r = assemble("q", vec![], &|_| None, &plan, 0);
        assert!(!r.semantic_ready);
        assert_eq!(r.warnings.len(), 1);
    }
}
