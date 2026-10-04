//! Plain text, RTF and PDF extraction, all bounded.

use super::{read_text_bounded, Extracted, MAX_TEXT_BYTES};
use crate::error::{ErrorKind, HeftyError, Result};
use std::path::Path;

/// Plain text, with HTML tags stripped for html/htm.
pub fn extract_plain(path: &Path) -> Result<Extracted> {
    let raw = read_text_bounded(path, MAX_TEXT_BYTES)?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let text = if ext == "html" || ext == "htm" {
        strip_html(&raw)
    } else {
        raw
    };
    Ok(Extracted {
        text,
        ..Default::default()
    })
}

/// Minimal RTF to text. Strips control words, keeps the printable runs.
pub fn extract_rtf(path: &Path) -> Result<Extracted> {
    let src = read_text_bounded(path, MAX_TEXT_BYTES)?;
    Ok(Extracted {
        text: rtf_to_text(&src),
        ..Default::default()
    })
}

pub fn rtf_to_text(src: &str) -> String {
    let mut out = String::with_capacity(src.len() / 4);
    let mut chars = src.chars().peekable();
    let mut brace_depth = 0usize;
    // Destinations whose content must be dropped (\fonttbl, \colortbl, ...).
    let mut skipping_dest = false;

    while let Some(c) = chars.next() {
        match c {
            '{' => {
                brace_depth += 1;
                // Entering a group must NOT clear the destination flag: the
                // contents of \fonttbl live in their own nested group, and
                // clearing here would let font names leak into the text.
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                skipping_dest = false;
            }
            '\\' => {
                // Read a control word or a control symbol.
                let mut word = String::new();
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_alphabetic() {
                        word.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                let mut arg = String::new();
                if let Some(&n) = chars.peek() {
                    if n == '-' || n.is_ascii_digit() {
                        while let Some(&d) = chars.peek() {
                            if d == '-' || d.is_ascii_digit() {
                                arg.push(d);
                                chars.next();
                            } else {
                                break;
                            }
                        }
                    }
                }
                match word.as_str() {
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object"
                    | "themedata" | "colorschememapping" | "datastore" | "listtable"
                    | "rsidtbl" => skipping_dest = true,
                    // \par, \line, \row, \cell become whitespace so words do not fuse.
                    "par" | "line" | "row" | "cell" | "tab" | "sect" | "page" => {
                        if !out.ends_with(char::is_whitespace) {
                            out.push(' ');
                        }
                    }
                    "u" => {
                        // \uN unicode escape: approximate with the replacement char.
                        // Full mapping needs a codepage table; this keeps words separated.
                        if let Ok(n) = arg.parse::<i32>() {
                            if n > 0 {
                                if let Some(ch) = char::from_u32(n as u32) {
                                    out.push(ch);
                                }
                            }
                        }
                        // Skip the fallback characters that follow \uN.
                        let mut skip = 0;
                        while skip < arg.len().min(1) {
                            chars.next();
                            skip += 1;
                        }
                    }
                    _ => {}
                }
                // Consume a single control symbol such as \', \*, \~.
                if word.is_empty() {
                    if let Some(&s) = chars.peek() {
                        if !s.is_ascii_alphabetic() && s != ' ' && brace_depth > 0 {
                            if !skipping_dest {
                                out.push(' ');
                            }
                            chars.next();
                        }
                    }
                }
            }
            c if c.is_whitespace() => {
                if !out.ends_with(char::is_whitespace) && !out.is_empty() {
                    out.push(' ');
                }
            }
            c => {
                let _ = brace_depth;
                if !skipping_dest && !c.is_control() {
                    out.push(c);
                }
            }
        }
    }
    normalize_ws(&out)
}

/// Strip tags and decode the small set of entities that matter for indexing.
pub fn strip_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len() / 2);
    let mut in_tag = false;
    let mut prev_ws = true;
    for c in src.chars() {
        if in_tag {
            if c == '>' {
                in_tag = false;
                // Tags separate words: <p>a</p><p>b</p> must not yield "ab".
                out.push(' ');
            }
            continue;
        }
        match c {
            '<' => in_tag = true,
            c if c.is_whitespace() => {
                if !prev_ws {
                    out.push(' ');
                    prev_ws = true;
                }
            }
            c => {
                out.push(c);
                prev_ws = false;
            }
        }
    }
    decode_entities(&out)
}

fn decode_entities(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = match rest.find(';') {
            Some(e) if e <= 10 => e,
            _ => {
                out.push(' ');
                rest = &rest[1..];
                continue;
            }
        };
        let entity = &rest[1..end];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => {
                out.push(' ');
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn normalize_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_ws = true;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_ws {
                out.push(' ');
                last_ws = true;
            }
        } else if c.is_control() {
            continue;
        } else {
            out.push(c);
            last_ws = false;
        }
    }
    out.trim().to_string()
}

/// PDF text extraction with a scan fallback marker.
///
/// A PDF whose pages carry only images returns `needs_scan_fallback`, which the
/// indexer turns into an OCR attempt or an explicit per-file error. It is never
/// silently reported as an empty document.
pub fn extract_pdf(path: &Path) -> Result<Extracted> {
    let bytes = super::read_bounded(path, MAX_TEXT_BYTES as u64)?;
    match pdf_extract::extract_text_from_mem(&bytes) {
        Ok(text) => {
            let normalized = normalize_ws(&text);
            if normalized.is_empty() {
                Ok(Extracted {
                    text: String::new(),
                    needs_scan_fallback: true,
                    warning: Some(
                        "This PDF has no text layer (it is a scan). Running OCR.".to_string(),
                    ),
                    ..Default::default()
                })
            } else {
                Ok(Extracted {
                    text: normalized,
                    ..Default::default()
                })
            }
        }
        Err(e) => {
            // A malformed PDF is reported per file, never counted as empty text.
            if looks_like_encrypted_pdf(&bytes) {
                Ok(Extracted {
                    text: String::new(),
                    needs_scan_fallback: true,
                    warning: Some(
                        "This PDF is password-protected or malformed. Its contents were not indexed."
                            .to_string(),
                    ),
                    ..Default::default()
                })
            } else {
                Err(HeftyError::new(
                    ErrorKind::Extraction,
                    format!("Could not read this PDF: {}", first_line(&e.to_string())),
                    "Open the PDF to confirm it is not damaged, then rescan this folder.",
                )
                .with_path(path))
            }
        }
    }
}

fn first_line(s: &str) -> String {
    s.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("unknown error")
        .trim()
        .to_string()
}

fn looks_like_encrypted_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    String::from_utf8_lossy(head).contains("/Encrypt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtf_control_words_are_stripped() {
        let rtf = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Helvetica;}}\f0\fs24 Invoice \b total\b0 42.\par Next line}";
        let text = rtf_to_text(rtf);
        assert!(text.contains("Invoice"));
        assert!(text.contains("total"));
        assert!(text.contains("42."));
        assert!(text.contains("Next line"));
        assert!(!text.contains("fonttbl"));
        assert!(!text.contains("Helvetica"));
        assert!(!text.contains("rtf1"));
    }

    #[test]
    fn html_tags_and_entities_are_normalized() {
        let html = "<html><body><p>Total &pound;42 &amp; tax</p><br/><div>Line&nbsp;two</div></body></html>";
        let text = strip_html(html);
        assert!(text.contains("Total"));
        assert!(text.contains("42"));
        assert!(text.contains("&"));
        assert!(!text.contains("<p>"));
    }

    #[test]
    fn whitespace_is_collapsed() {
        assert_eq!(normalize_ws("  a \n\t b  "), "a b");
        assert_eq!(normalize_ws(""), "");
    }

    #[test]
    fn plain_text_reads_real_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("invoice.txt");
        std::fs::write(&p, "Acme Corp\nInvoice 42\nTotal: 100.00").unwrap();
        let e = extract_plain(&p).unwrap();
        assert!(e.text.contains("Invoice 42"));
        assert!(e.text.contains("100.00"));
    }

    #[test]
    fn encrypted_pdf_is_reported_not_silently_empty() {
        assert!(looks_like_encrypted_pdf(b"%PDF-1.7\n/Encrypt 9 0 R"));
        assert!(!looks_like_encrypted_pdf(b"%PDF-1.7\nplain"));
    }
}
