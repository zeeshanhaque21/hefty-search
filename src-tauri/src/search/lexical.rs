//! Lexical retrieval: exact, substring and typo-tolerant matching.
//!
//! The inverted index is built in memory from decrypted records on open, so no
//! plaintext full-text table is ever written to disk. Matching is deliberately
//! layered so a strong exact hit always outranks a weak fuzzy one.

use crate::model::Evidence;
use std::collections::{HashMap, HashSet};

/// Tokenized view of one record.
#[derive(Debug, Clone)]
struct Entry {
    id: String,
    name_tokens: Vec<String>,
    path_tokens: Vec<String>,
    text_tokens: Vec<String>,
    /// Original display strings, kept so snippets show the file as the user
    /// knows it. Matching uses the tokens; presenting must not.
    name: String,
    text: String,
    /// True when text_tokens came from OCR rather than an embedded text layer.
    ocr: bool,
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
    /// Fine-grained internal evidence, mapped to the wire union at the edge.
    pub evidence: Evidence,
    /// Bounded context around the strongest match, for the UI snippet.
    pub snippet: String,
}

/// Upper bound on fuzzy probes per query, so a pathological query cannot make
/// search quadratic over a large library.
const MAX_FUZZY_PROBES: usize = 4_000;
/// Longest token considered for fuzzy matching.
const MAX_FUZZY_TOKEN_LEN: usize = 24;

impl LexicalIndex {
    /// `rows` is (id, name, path, extracted text, text-came-from-ocr).
    pub fn build(rows: &[(String, String, String, String, bool)]) -> Self {
        let mut entries = Vec::with_capacity(rows.len());
        let mut postings: HashMap<String, Vec<u32>> = HashMap::new();

        for (i, (id, name, path, text, ocr)) in rows.iter().enumerate() {
            let entry = Entry {
                id: id.clone(),
                name_tokens: tokenize(name),
                path_tokens: tokenize(path),
                text_tokens: tokenize(text),
                name: name.clone(),
                text: text.clone(),
                ocr: *ocr,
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

        Self {
            entries,
            postings,
            vocabulary,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up a record id.
    pub fn get(&self, id: &str) -> Option<LexicalHit> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| LexicalHit {
                id: e.id.clone(),
                score: 0.0,
                evidence: Evidence::ExactName,
                snippet: String::new(),
            })
    }

    /// Run a lexical query, returning hits sorted by descending score.
    pub fn search(&self, query: &str) -> Vec<LexicalHit> {
        let terms = tokenize(query);
        if terms.is_empty() {
            return Vec::new();
        }
        let mut scores: HashMap<String, (f32, Evidence)> = HashMap::new();

        for term in &terms {
            // 1. Exact token hit, weighted by where it appeared.
            if let Some(list) = self.postings.get(term) {
                for &ord in list {
                    let e = &self.entries[ord as usize];
                    let (weight, evidence) = if e.name_tokens.contains(term) {
                        (1.0, Evidence::ExactName)
                    } else if e.path_tokens.contains(term) {
                        (0.8, Evidence::ExactText)
                    } else if e.ocr {
                        // A hit inside recognised text is labelled as OCR so the
                        // UI never presents it as a document text match.
                        (0.55, Evidence::Ocr)
                    } else {
                        (0.55, Evidence::ExactText)
                    };
                    bump(&mut scores, &e.id, weight, evidence);
                }
            }

            // 2. Prefix hit on a distinctive token.
            if term.len() >= 3 {
                for (token, list) in &self.postings {
                    if token.len() > term.len() && token.starts_with(term.as_str()) {
                        for &ord in list {
                            let e = &self.entries[ord as usize];
                            let w = if e.name_tokens.contains(token) {
                                0.7
                            } else {
                                0.45
                            };
                            bump(&mut scores, &e.id, w, Evidence::Prefix);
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
                        let w = if e.name_tokens.contains(token) {
                            0.55
                        } else {
                            0.3
                        };
                        bump(&mut scores, &e.id, w, Evidence::Fuzzy);
                    }
                }
            }
        }

        let mut hits: Vec<LexicalHit> = scores
            .into_iter()
            .map(|(id, (raw, ev))| {
                // Squash to 0..1 so lexical and semantic scores are comparable.
                let score = (raw / (raw + 1.0)).clamp(0.0, 1.0);
                LexicalHit {
                    id,
                    score,
                    evidence: ev,
                    snippet: String::new(),
                }
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
        });
        hits
    }

    /// Bounded snippet around the first matching term.
    pub fn snippet_for(&self, id: &str, query: &str) -> String {
        let Some(e) = self.entries.iter().find(|e| e.id == id) else {
            return String::new();
        };
        let terms = tokenize(query);
        // Window the original strings, not the token stream: tokens have lost
        // punctuation and case, so a snippet built from them renders an amount
        // like "4182.75" as "4182 75" and a filename as "invoice 4471 txt".
        // A token that matched only fuzzily has no literal occurrence, so those
        // fall through to the token-joined views.
        for t in &terms {
            if let Some(s) = window_around(&e.name, t) {
                return s;
            }
        }
        for t in &terms {
            if let Some(s) = window_around(&e.text, t) {
                return s;
            }
        }
        for t in &terms {
            if let Some(s) = window_around(&e.name_tokens.join(" "), t) {
                return s;
            }
        }
        truncate_words(&e.name, 12)
    }
}

/// Accumulate score for a record.
///
/// Keys are owned strings: the map outlives the `&self.entries` borrow it is
/// populated from, so borrowing ids here would not compile.
fn bump(scores: &mut HashMap<String, (f32, Evidence)>, id: &str, w: f32, ev: Evidence) {
    // An exact match must never be downgraded to a fuzzy label by a later,
    // weaker probe over the same record.
    scores
        .entry(id.to_string())
        .and_modify(|e| {
            e.0 += w;
            // Keep the strongest evidence: exact name beats fuzzy body text.
            if ev < e.1 {
                e.1 = ev;
            }
        })
        .or_insert((w, ev));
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
    // Two rolling rows: `prev` is row i-1, `cur` is row i. `prev2` is retained
    // for the transposition term, which is what makes this Damerau rather than
    // plain Levenshtein (so "invocie" is one transposition, not two edits).
    let mut prev2: Vec<usize> = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur: Vec<usize> = vec![0; b.len() + 1];

    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(prev2[j - 2] + 1);
            }
            cur[j] = best;
            row_min = row_min.min(cur[j]);
        }
        // Every remaining row can only grow, so an over-budget row ends the scan.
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

/// Find `needle` case-insensitively, returning the ORIGINAL byte range of the
/// match.
///
/// `str::find` on a lowercased copy returns a byte offset into THAT copy, and
/// that offset is meaningless against the original whenever lowercasing changes
/// the byte length: `U+0130` (2 bytes) lowercases to 3 bytes, so a long run of
/// such characters pushes the offset past the end of the original and an
/// index-derived slice runs out of bounds. Instead of reusing the offset, walk
/// the original characters and record where each character boundary of the
/// lowercase stream came from, then translate through that map.
///
/// Guarantees: both returned offsets are char boundaries of `haystack`,
/// `start <= end`, and both are within `haystack.len()`.
fn find_case_insensitive(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let low_needle = needle.to_lowercase();
    let mut low = String::with_capacity(haystack.len());
    // (byte offset in `low`, byte offset in `haystack`) at each character
    // boundary reached while building the lowercase stream.
    let mut marks: Vec<(usize, usize)> = Vec::with_capacity(haystack.len() / 2 + 2);
    marks.push((0, 0));
    for (i, ch) in haystack.char_indices() {
        low.extend(ch.to_lowercase());
        marks.push((low.len(), i + ch.len_utf8()));
    }

    let idx = low.find(&low_needle)?;
    let end_low = idx + low_needle.len();
    // Last boundary at or before the match start; the first boundary at or after
    // the match end. If either lands inside a single character's expansion, the
    // clamp widens to the whole character rather than splitting it.
    let start_orig = marks
        .iter()
        .rev()
        .find(|(l, _)| *l <= idx)
        .map(|(_, o)| *o)?;
    let end_orig = marks.iter().find(|(l, _)| *l >= end_low).map(|(_, o)| *o)?;
    Some((start_orig, end_orig))
}

fn window_around(haystack: &str, needle: &str) -> Option<String> {
    let (match_start, match_end) = find_case_insensitive(haystack, needle)?;

    // Both match offsets are already char boundaries, so clamping the radius
    // around them cannot split a character if we snap back to a boundary.
    let mut s = match_start.saturating_sub(SNIPPET_RADIUS);
    while s > 0 && !haystack.is_char_boundary(s) {
        s -= 1;
    }
    let mut e = (match_end + SNIPPET_RADIUS).min(haystack.len());
    while e < haystack.len() && !haystack.is_char_boundary(e) {
        e += 1;
    }

    // s <= match_start and e >= match_end by construction, so the slice is valid
    // and always contains the matched needle.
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
            (
                "r1".into(),
                "invoice-4471.pdf".into(),
                "/docs/invoice-4471.pdf".into(),
                "ACME invoice 4471 total due 129.50".into(),
                false,
            ),
            (
                "r2".into(),
                "screenshot.png".into(),
                "/shots/screenshot.png".into(),
                "Stack trace NullPointerException".into(),
                false,
            ),
            (
                "r3".into(),
                "notes.md".into(),
                "/notes.md".into(),
                "groceries milk bread coffee".into(),
                false,
            ),
        ])
    }

    #[test]
    fn exact_token_outranks_body_only_match() {
        let hits = idx().search("invoice");
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "r1");
        assert_eq!(hits[0].evidence, Evidence::ExactName);
        // The squash maps a raw weight of 1.0 to exactly 0.5.
        assert!(hits[0].score >= 0.5 && hits[0].score <= 1.0);
    }

    #[test]
    fn typo_is_tolerated_within_budget() {
        let hits = idx().search("invocie");
        assert!(
            hits.iter().any(|h| h.id == "r1"),
            "single-edit typo must match"
        );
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
        assert_eq!(hits[0].evidence, Evidence::Prefix);
    }

    #[test]
    fn an_interior_substring_is_not_matched_as_a_token() {
        // "voice" sits inside "invoice" but is neither a whole token nor a
        // prefix of one, so it must not match. Reporting it would imply the
        // index silently performs substring search.
        let hits = idx().search("voice");
        assert!(
            hits.is_empty(),
            "interior substrings must not match: {hits:?}"
        );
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
            assert!(
                h.score >= 0.0 && h.score <= 1.0,
                "score out of range: {}",
                h.score
            );
        }
    }

    #[test]
    fn edit_distance_is_correct() {
        assert!(within_edits("invoice", "invocie", 1));
        assert!(!within_edits("invoice", "xyz", 1));
        assert!(within_edits("cat", "cut", 1));
        // One substitution is one edit, so this is inside the budget.
        assert!(within_edits("", "a", 1));
        assert!(!within_edits("", "a", 0));
        assert!(within_edits("same", "same", 0));
    }

    #[test]
    fn tokenize_drops_punctuation_and_noise() {
        assert_eq!(
            tokenize("Invoice-4471 (final).PDF"),
            vec!["invoice", "4471", "final", "pdf"]
        );
        assert!(tokenize("a b c").is_empty(), "single chars are noise");
    }

    #[test]
    fn snippet_is_bounded_and_elided() {
        let filler = "word ".repeat(400);
        let long = format!("{filler} needle {filler}");
        let ix = LexicalIndex::build(&[(
            "r1".into(),
            "long.txt".into(),
            "/long.txt".into(),
            long,
            false,
        )]);
        let s = ix.snippet_for("r1", "needle");
        assert!(s.chars().count() < 200, "snippet too long: {}", s.len());
        // The hit sits in the middle of the record, so it is elided on both sides.
        assert!(s.starts_with('…'), "expected a left ellipsis: {s:?}");
        assert!(s.ends_with('…'), "expected a right ellipsis: {s:?}");
        assert!(s.contains("needle"));
    }

    #[test]
    fn snippet_respects_multibyte_boundaries() {
        let text = "héllo wörld ünïcode ".repeat(30);
        let ix =
            LexicalIndex::build(&[("r1".into(), "u.txt".into(), "/u.txt".into(), text, false)]);
        let s = ix.snippet_for("r1", "ünïcode");
        // Would panic on a split boundary; assert it renders cleanly.
        assert!(s.contains("ünïcode"));
    }

    #[test]
    fn snippet_window_survives_an_expanding_lowercase_prefix() {
        // U+0130 is 2 bytes but lowercases to 3, so the lowercased copy is far
        // longer than the original and a naive byte offset runs past its end.
        let text = format!("{} needlemarker tail", "\u{0130}".repeat(1000));
        let s =
            window_around(&text, "needlemarker").expect("a matching needle must produce a window");
        assert!(s.contains("needlemarker"), "the match must be shown: {s:?}");
        assert!(
            s.chars().count() < 200,
            "the window must stay bounded: {}",
            s.len()
        );
        assert!(!s.contains('\u{FFFD}'), "no split characters: {s:?}");
        // The characters before the match must be intact original characters.
        assert!(
            s.contains('\u{0130}'),
            "surrounding text must be preserved: {s:?}"
        );
    }

    #[test]
    fn case_insensitive_match_returns_original_offsets() {
        // ASCII: byte-identical either way.
        assert_eq!(find_case_insensitive("hello world", "world"), Some((6, 11)));
        // Case-insensitive, and both offsets land on original char boundaries.
        let hay = "Grüße MÜLLER heute";
        let (s, e) = find_case_insensitive(hay, "müller").expect("case-insensitive match");
        assert!(hay.is_char_boundary(s) && hay.is_char_boundary(e));
        assert!(s <= e);
        assert_eq!(&hay[s..e].to_lowercase(), "müller");
    }

    #[test]
    fn window_is_bounded_and_correct_for_emoji_and_cjk() {
        for (text, needle) in [
            (
                "🎉🎉🎉 party 🎉🎉 needlemarker 🎉🎉🎉🎉🎉🎉",
                "needlemarker",
            ),
            (
                &format!(
                    "{}needlemarker{}",
                    "日本語のテキストです".repeat(20),
                    "終わり".repeat(10)
                ),
                "needlemarker",
            ),
        ] {
            let s = window_around(text, needle).expect("must find the needle");
            assert!(s.contains(needle), "needle must be present for {text:?}");
            assert!(!s.contains('\u{FFFD}'), "no split characters for {text:?}");
        }
    }

    #[test]
    fn unicode_tokenization_keeps_non_ascii_words() {
        assert_eq!(
            tokenize("Rechnung Müller über 42"),
            vec!["rechnung", "müller", "über", "42"]
        );
    }

    #[test]
    fn exact_label_survives_a_weaker_fuzzy_probe() {
        // "invoice" appears exactly; "invocie" also fuzzy-matches. The exact
        // label must win.
        let hits = idx().search("invoice invocie");
        let r1 = hits.iter().find(|h| h.id == "r1").unwrap();
        assert_eq!(r1.evidence, Evidence::ExactName);
    }
}
