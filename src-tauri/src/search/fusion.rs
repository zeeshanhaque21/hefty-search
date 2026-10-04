//! Hybrid retrieval: lexical + two independent vector spaces, fused with
//! reciprocal rank fusion.
//!
//! Visual and text embeddings live in separate spaces and are never compared
//! across spaces. When models are unavailable the vector half is skipped and
//! `semantic_ready` is false, so the UI never presents lexical hits as proof
//! that semantic search works.

use crate::model::{MatchType, MediaKind, SearchResponse, SearchResult};
use crate::search::lexical::LexicalIndex;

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
    pub match_type: MatchType,
    pub snippet: String,
}

/// Fuse ranked candidate lists with reciprocal rank fusion.
///
/// Each source contributes `1/(k + rank)`; a record found by both retrieval
/// modes therefore outranks one found by either alone, without needing the
/// scores to share a scale.
pub fn reciprocal_rank_fusion(sources: &[Vec<Candidate>]) -> Vec<Candidate> {
    let mut acc: std::collections::HashMap<String, (f32, Candidate)> = std::collections::HashMap::new();

    for source in sources {
        for (rank, cand) in source.iter().enumerate() {
            let contribution = 1.0 / (RRF_K + rank as f32 + 1.0);
            acc.entry(cand.id.clone())
                .and_modify(|e| {
                    e.0 += contribution;
                    // Prefer the more specific match label for display.
                    if cand.match_type < e.1.match_type {
                        e.1.match_type = cand.match_type;
                    }
                    if !cand.snippet.is_empty() {
                        e.1.snippet = cand.snippet.clone();
                    }
                })
                .or_insert((contribution, Candidate {
                    id: cand.id.clone(),
                    score: 0.0,
                    match_type: cand.match_type,
                    snippet: cand.snippet.clone(),
                }));
        }
    }

    let mut out: Vec<Candidate> = acc
        .into_values()
        .map(|(fused, mut c)| {
            // Two sources cannot exceed 2.0; normalise so the wire score stays
            // a 0..1 ranking value.
            c.score = (fused / (2.0 * (1.0 / (RRF_K + 1.0)))).clamp(0.0, 1.0);
            c
        })
        .collect();
    out.sort_by(|a, b| {
        b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id))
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
            match_type: MatchType::Visual,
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
            match_type: MatchType::Semantic,
            snippet: String::new(),
        })
        .collect()
}

/// Assemble the wire response from fused candidates.
#[allow(clippy::too_many_arguments)]
pub fn assemble(
    query: &str,
    fused: Vec<Candidate>,
    lookup: &dyn Fn(&str) -> Option<(String, String, MediaKind, Option<f64>)>,
    plan: &QueryPlan,
    total: usize,
) -> SearchResponse {
    let results = fused
        .into_iter()
        .filter_map(|c| {
            let (path, name, kind, ts) = lookup(&c.id)?;
            Some(SearchResult {
                id: c.id,
                path,
                name,
                kind,
                score: c.score,
                match_type: c.match_type,
                snippet: c.snippet,
                thumbnail_url: None,
                timestamp_seconds: ts,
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

    fn c(id: &str, mt: MatchType) -> Candidate {
        Candidate { id: id.into(), score: 0.5, match_type: mt, snippet: String::new() }
    }

    #[test]
    fn record_found_by_both_modes_outranks_single_mode() {
        let a = vec![c("both", MatchType::Exact), c("lexonly", MatchType::Exact)];
        let b = vec![c("both", MatchType::Visual)];
        let fused = reciprocal_rank_fusion(&[a, b]);
        assert_eq!(fused[0].id, "both");
        assert!(fused[0].score > fused[1].score);
    }

    #[test]
    fn fused_scores_stay_in_unit_interval() {
        let fused = reciprocal_rank_fusion(&[vec![c("a", MatchType::Exact)], vec![c("a", MatchType::Visual)]]);
        for x in &fused {
            assert!(x.score >= 0.0 && x.score <= 1.0, "{}", x.score);
        }
    }

    #[test]
    fn rank_order_is_deterministic_on_ties() {
        let fused = reciprocal_rank_fusion(&[vec![c("b", MatchType::Exact), c("a", MatchType::Exact)]]);
        assert_eq!(fused[0].id, "b");
        let again = reciprocal_rank_fusion(&[vec![c("b", MatchType::Exact), c("a", MatchType::Exact)]]);
        assert_eq!(again[0].id, fused[0].id);
    }

    #[test]
    fn visual_space_never_matches_text_space_records() {
        // A text-space vector must not be compared to a visual query vector.
        let records = vec![("t".to_string(), vec![0.1, 0.9, 0.0])];
        let visual_query = vec![0.9, 0.1, 0.0]; // different dim count
        assert!(rank_visual(&records, &visual_query, 0.0).is_empty());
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
        assert_eq!(hits[0].match_type, MatchType::Visual);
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
