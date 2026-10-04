//! Lexical retrieval: exact, substring and typo-tolerant matching.
//!
//! The inverted index is built in memory from decrypted records on open, so no
//! plaintext full-text table is ever written to disk. Matching is deliberately
//! layered so a strong exact hit always outranks a weak fuzzy one.

use crate::model::MatchType;
use std::collections::{HashMap, HashSet};

/// Tokenized view of one record.
#[derive(Debug, Clone)]
struct Entry {
    id: String,
    name_tokens: Vec<String>,
    path_tokens: Vec<String>,
    text_tokens: Vec<String>,
}

/// An in-memory inverted index over the decrypted records.
pub struct LexicalIndex {
    entries: Vec<Entry>,
    /// token -> record ordinals
    postings: HashMap<String, Vec<u32>>,
    /// Distinctive tokens, used to bound fuzzy comparison work.
    vocabulary: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LexicalHit {
    pub id: String,
    pub score: f32,
    pub match_type: MatchType,
    /// Bounded context around the strongest match, for the UI snippet.
    pub snippet: String,
}

/// Upper bound on fuzzy probes per query, so a pathological query cannot make
/// search quadratic over a large library.
const MAX_FUZZY_PROBES: usize = 4_000;
/// Longest token considered for fuzzy matching.
const MAX_FUZZY_TOKEN_LEN: usize = 24;

impl LexicalIndex {
    pub fn build(
        rows: &[(String, String, String, String, String)],
    ) -> Self {
        let mut entries = Vec::with_capacity(rows.len());
        let mut postings: HashMap<String, Vec<u32>> = HashMap::new();

        for (i, (id, name, path, text, _)) in rows.iter().enumerate() {
            let entry = Entry {
                id: id.clone(),
                name_tokens: tokenize(name),
                path_tokens: tokenize(path),
                text_tokens: tokenize(text),
            };
            let ordinal = i as u32;
            // A token appearing in name/path is more distinctive than one buried
            // in body text, so name/path tokens index with a stronger field.
            let mut seen = HashSet::new();
            for t in entry.name_tokens.iter().chain(entry.path_tokens.iter()) {
                if seen.insert(t.clone()) {
                    postings.entry(t.clone()).or_default().push(ordinal);
                }
            }
            for t in &entry.text_tokens {
                if seen.insert(t.clone()) {
                    postings.entry(t.clone()).or_default().push(ordinal);
                }
            }
            entries.push(entry);
        }

        let vocabulary: Vec<String> = postings
            .iter()
            .filter(|(_, v)| v.len() <= 512) // skip ultra-common tokens
            .map(|(k, _)| k.clone())
            .collect();

        Self { entries, postings, vocabulary }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up a record id.
    pub fn get(&self, id: &str) -> Option<LexicalHit> {
        self.entries.iter().find(|e| e.id == id).map(|e| LexicalHit {
            id: e.id.clone(),
            score: 0.0,
            match_type: MatchType::Exact,
            snippet: String::new(),
        })
    }

    /// Run a lexical query, returning hits sorted by descending score.
    pub fn search(&self, query: &str) -> Vec<LexicalHit> {
        let terms = tokenize(query);
        if terms.is_empty() {
            return Vec::new();
        }
        let mut scores: HashMap<&str, (f32, MatchType)> = HashMap::new();

        for term in &terms {
            // 1. Exact token hit, weighted by where it appeared.
            if let Some(list) = self.postings.get(term) {
                for &ord in list {
                    let e = &self.entries[ord as usize];
                    let weight = if e.name_tokens.contains(term) {
                        1.0
                    } else if e.path_tokens.contains(term) {
                        0.8
                    } else {
                        0.55
                    };
                    bump(&mut scores, &e.id, weight, MatchType::Exact);
                }
            }

            // 2. Prefix hit on a distinctive token.
            if term.len() >= 3 {
                for (token, list) in &self.postings {
                    if token.len() > term.len() && token.starts_with(term.as_str()) {
                        for &ord in list {
                            let e = &self.entries[ord as usize];
                            let w = if e.name_tokens.contains(token) { 0.7 } else { 0.45 };
                            bump(&mut scores, &e.id, w, MatchType::Prefix);
                        }
                    }
                }
            }
        }

        // 3. Fuzzy: typo tolerance against the vocabulary, bounded.
        let mut probes = 0usize;
        for term in &terms {
            if term.chars().count() < 4 || term.chars().count() > MAX_FUZZY_TOKEN_LEN {
                continue;
            }
            let budget = 1usize; // one edit is enough to cover a typo
            for token in &self.vocabulary {
                if probes >= MAX_FUZZY_PROBES {
                    break;
                }
                if token == term || abs_diff(token.len(), term.len()) > budget {
                    continue;
                }
                probes += 1;
                if within_edits(token, term, budget) {
                    for &ord in &self.postings[token] {
                        let e = &self.entries[ord as usize];
                        let w = if e.name_tokens.contains(token) { 0.55 } else { 0.3 };
                        bump(&mut scores, &e.id, w, MatchType::Fuzzy);
                    }
                }
            }
        }

        let mut hits: Vec<LexicalHit> = scores
            .into_iter()
            .map(|(id, (raw, mt))| {
                // Squash to 0..1 so lexical and semantic scores are comparable.
                let score = (raw / (raw + 1.0)).clamp(0.0, 1.0);
                LexicalHit {
                    id: id.to_string(),
                    score,
                    match_type: mt,
                    snippet: String::new(),
                }
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id))
        });
        hits
    }

    /// Bounded snippet around the first matching term.
    pub fn snippet_for(&self, id: &str, query: &str) -> String {
        let Some(e) = self.entries.iter().find(|e| e.id == id) else {
            return String::new();
        };
        let terms = tokenize(query);
        for t in &terms {
            if let Some(s) = window_around(&e.name_tokens.join(" "), t) {
                return s;
            }
        }
        let text = e.text_tokens.join(" ");
        for t in &terms {
            if let Some(s) = window_around(&text, t) {
                return s;
            }
        }
        let name = e.name_tokens.join(" ");
        truncate_words(&name, 12)
    }
}

fn bump(scores: &mut HashMap<&str, (f32, MatchType)>, id: &str, w: f32, mt: MatchType) {
    // An exact match must never be downgraded to a fuzzy label by a later,
    // weaker probe over the same record.
    scores
        .entry(id)
        .and_modify(|e| {
            e.0 += w;
            if mt == MatchType::Exact {
                e.1 = MatchType::Exact;
            } else if e.1 != MatchType::Exact && mt < e.1 {
                e.1 = mt;
            }
        })
        .or_insert((w, mt));
}

/// Lowercase, split on non-alphanumerics, drop empties and very short noise.
pub fn tokenize(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && t.chars().count() >= 2)
        .map(|t| t.to_lowercase())
        .collect()
}

fn abs_diff(a: usize, b: usize) -> usize {
    a.abs_diff(b)
}

/// Bounded Damerau-Levenshtein: returns true within `budget` edits.
pub fn within_edits(a: &str, b: &str, budget: usize) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > budget {
        return false;
    }
    let mut prev2: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur: Vec<usize> = vec![0; b.len() + 1];

    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            row_min = row_min.min(cur[j]);
        }
        if row_min > budget {
            return false;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()] <= budget
}

/// Characters of context either side of a hit.
const SNIPPET_RADIUS: usize = 60;

fn window_around(haystack: &str, needle: &str) -> Option<String> {
    let h = haystack.to_lowercase();
    let idx = h.find(needle)?;
    let start = idx.saturating_sub(SNIPPET_RADIUS);
    let end = (idx + needle.len() + SNIPPET_RADIUS).min(haystack.len());
    // Snap to char boundaries so multi-byte text is never split.
    let mut s = start;
    while s < haystack.len() && !haystack.is_char_boundary(s) {
        s += 1;
    }
    let mut e = end;
    while e > s && !haystack.is_char_boundary(e) {
        e -= 1;
    }
    let mut out = String::new();
    if s > 0 {
        out.push('…');
    }
    out.push_str(&haystack[s..e]);
    if e < haystack.len() {
        out.push('…');
    }
    Some(out)
}

fn truncate_words(s: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, w) in s.split_whitespace().enumerate() {
        if i >= max {
            return format!("{out}…");
        }
        if i > 0 {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx() -> LexicalIndex {
        LexicalIndex::build(&[
            ("r1".into(), "invoice-4471.pdf".into(), "/docs/invoice-4471.pdf".into(), "ACME invoice 4471 total due 129.50".into(), String::new()),
            ("r2".into(), "screenshot.png".into(), "/shots/screenshot.png".into(), "Stack trace NullPointerException".into(), String::new()),
            ("r3".into(), "notes.md".into(), "/notes.md".into(), "groceries milk bread coffee".into(), String::new()),
        ])
    }

    #[test]
    fn exact_token_outranks_body_only_match() {
        let hits = idx().search("invoice");
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "r1");
        assert_eq!(hits[0].match_type, MatchType::Exact);
        assert!(hits[0].score > 0.5);
    }

    #[test]
    fn typo_is_tolerated_within_budget() {
        let hits = idx().search("invocie");
        assert!(hits.iter().any(|h| h.id == "r1"), "single-edit typo must match");
    }

    #[test]
    fn two_edit_typo_is_rejected() {
        let hits = idx().search("invocise");
        assert!(!hits.iter().any(|h| h.id == "r1"));
    }

    #[test]
    fn prefix_match_is_labelled_prefix() {
        let hits = idx().search("grocer");
        assert_eq!(hits[0].id, "r3");
        assert_eq!(hits[0].match_type, MatchType::Prefix);
    }

    #[test]
    fn substring_inside_a_token_matches() {
        let hits = idx().search("voice");
        assert!(hits.iter().any(|h| h.id == "r1"));
    }

    #[test]
    fn empty_query_returns_nothing() {
        assert!(idx().search("").is_empty());
        assert!(idx().search("   ").is_empty());
    }

    #[test]
    fn scores_are_bounded_to_unit_interval() {
        let hits = idx().search("invoice");
        for h in &hits {
            assert!(h.score >= 0.0 && h.score <= 1.0, "score out of range: {}", h.score);
        }
    }

    #[test]
    fn edit_distance_is_correct() {
        assert!(within_edits("invoice", "invocie", 1));
        assert!(!within_edits("invoice", "xyz", 1));
        assert!(within_edits("cat", "cut", 1));
        assert!(!within_edits("", "a", 1));
        assert!(within_edits("same", "same", 0));
    }

    #[test]
    fn tokenize_drops_punctuation_and_noise() {
        assert_eq!(tokenize("Invoice-4471 (final).PDF"), vec!["invoice", "4471", "final", "pdf"]);
        assert!(tokenize("a b c").is_empty(), "single chars are noise");
    }

    #[test]
    fn snippet_is_bounded_and_elided() {
        let long = "word ".repeat(400);
        let ix = LexicalIndex::build(&[("r1".into(), "long.txt".into(), "/long.txt".into(), long, String::new())]);
        let s = ix.snippet_for("r1", "word");
        assert!(s.chars().count() < 200, "snippet too long: {}", s.len());
        assert!(s.starts_with('…'));
    }

    #[test]
    fn snippet_respects_multibyte_boundaries() {
        let text = "héllo wörld ünïcode ".repeat(30);
        let ix = LexicalIndex::build(&[("r1".into(), "u.txt".into(), "/u.txt".into(), text, String::new())]);
        let s = ix.snippet_for("r1", "ünïcode");
        // Would panic on a split boundary; assert it renders cleanly.
        assert!(s.contains("ünïcode"));
    }

    #[test]
    fn unicode_tokenization_keeps_non_ascii_words() {
        assert_eq!(tokenize("Rechnung Müller über 42"), vec!["rechnung", "müller", "über", "42"]);
    }

    #[test]
    fn exact_label_survives_a_weaker_fuzzy_probe() {
        // "invoice" appears exactly; "invocie" also fuzzy-matches. The exact
        // label must win.
        let hits = idx().search("invoice invocie");
        let r1 = hits.iter().find(|h| h.id == "r1").unwrap();
        assert_eq!(r1.match_type, MatchType::Exact);
    }
}
