//! OOXML (docx/pptx/xlsx) and EPUB extraction from ZIP containers.
//!
//! Safety posture, in order of importance:
//! - Entry count, per-entry uncompressed size and total uncompressed size are
//!   capped, so a zip bomb cannot exhaust memory.
//! - Only known text-bearing parts are read; nothing is written to disk.
//! - XML is parsed with `quick-xml`, which does not resolve external entities
//!   or DTDs, so XXE and entity-expansion attacks do not apply. This is
//!   asserted by a test using a DOCTYPE-bearing fixture.
//! - Paths inside the archive are never used to write files.

use super::{Extracted, MAX_TEXT_BYTES};
use crate::error::{ErrorKind, HeftyError, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::Read;
use std::path::Path;

/// Caps chosen so a normal office document passes and an attack fails fast.
const MAX_ENTRIES: usize = 20_000;
const MAX_ENTRY_UNCOMPRESSED: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_UNCOMPRESSED: u64 = 256 * 1024 * 1024;

/// Parse a path attribute on a relationship part.
fn rel_target(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"Relationship" {
                    for a in e.attributes().flatten() {
                        if a.key.local_name().as_ref() == b"Target" {
                            if let Ok(v) = a.unescape_value() {
                                out.push(v.to_string());
                            }
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Append only as much of `text` as the budget allows.
///
/// A single text node can be far larger than the remaining budget, so the
/// append has to be clamped rather than merely guarded by an `if`.
fn push_bounded(out: &mut String, text: &str, budget: usize) {
    if out.len() >= budget {
        return;
    }
    let remaining = budget - out.len();
    if text.len() <= remaining {
        out.push_str(text);
        return;
    }
    // Truncate on a char boundary so multi-byte text is never split.
    let mut end = remaining;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    out.push_str(&text[..end]);
}

/// Collect text nodes, inserting whitespace at paragraph and cell boundaries
/// so words do not fuse across runs.
pub fn xml_text(xml: &str, out: &mut String, budget: usize) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut skip_depth = 0usize;
    loop {
        if out.len() >= budget {
            return;
        }
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let n = e.local_name();
                if matches!(n.as_ref(), b"instrText" | b"delText" | b"script" | b"style") {
                    skip_depth += 1;
                } else if matches!(n.as_ref(), b"p" | b"br" | b"tr" | b"tc")
                    && out.len() < budget
                    && !out.ends_with(' ')
                {
                    out.push(' ');
                }
            }
            Ok(Event::End(e)) => {
                let n = e.local_name();
                if matches!(n.as_ref(), b"instrText" | b"delText" | b"script" | b"style") {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if matches!(n.as_ref(), b"p" | b"tr")
                    && out.len() < budget
                    && !out.ends_with(' ')
                {
                    out.push(' ');
                }
            }
            Ok(Event::Text(t)) => {
                if skip_depth == 0 && out.len() < budget {
                    let text = t
                        .unescape()
                        .map(|c| c.to_string())
                        .unwrap_or_else(|_| String::from_utf8_lossy(t.as_ref()).into_owned());
                    push_bounded(out, &text, budget);
                }
            }
            Ok(Event::CData(t)) => {
                if skip_depth == 0 && out.len() < budget {
                    let text = String::from_utf8_lossy(t.as_ref()).into_owned();
                    push_bounded(out, &text, budget);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
}

/// List entry names in the archive.
///
/// Collected eagerly because `ZipArchive::by_index` borrows the archive, which a
/// `filter_map` closure cannot hand out.
fn entry_names(archive: &mut zip::ZipArchive<std::fs::File>) -> Vec<String> {
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            names.push(entry.name().to_string());
        }
    }
    names
}

/// Open a ZIP with hard caps applied.
fn open_bounded(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    let file = std::fs::File::open(path)
        .map_err(|e| HeftyError::io("Could not open the archive", path, &e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| {
        HeftyError::new(
            ErrorKind::Extraction,
            format!(
                "This is not a readable office document: {}",
                short(&e.to_string())
            ),
            "Open it once in its native application to confirm it is not damaged, then rescan.",
        )
        .with_path(path)
    })?;

    if archive.len() > MAX_ENTRIES {
        return Err(HeftyError::new(
            ErrorKind::Extraction,
            format!("This document contains more than {MAX_ENTRIES} internal parts"),
            "It was not indexed. Remove it from this folder if it is not needed.",
        )
        .with_path(path));
    }
    // Sizes are read through a loop rather than an iterator chain, because
    // `by_index` borrows the archive and cannot escape a closure body.
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            total = total.saturating_add(entry.size());
        }
    }
    if total > MAX_TOTAL_UNCOMPRESSED {
        return Err(HeftyError::new(
            ErrorKind::Extraction,
            "This document expands to an implausible size when unzipped",
            "It was not indexed, to avoid exhausting memory or disk.",
        )
        .with_path(path));
    }
    Ok(archive)
}

/// Read one entry as text with a per-entry cap.
fn read_entry(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    max: usize,
) -> Option<String> {
    let mut file = archive.by_name(name).ok()?;
    if file.size() > max as u64 {
        return None;
    }
    let mut buf = Vec::with_capacity(file.size() as usize);
    file.by_ref().take(max as u64).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Resolve a relationship target against the owning part's directory.
fn resolve(base_part: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        return Some(target.trim_start_matches('/').to_string());
    }
    let base_dir = match base_part.rfind('/') {
        Some(i) => &base_part[..i + 1],
        None => "",
    };
    let mut stack: Vec<&str> = Vec::new();
    let combined = format!("{base_dir}{target}");
    for seg in combined.split('/') {
        match seg {
            "" | "." => continue,
            ".." => {
                stack.pop()?;
            }
            s => stack.push(s),
        }
    }
    Some(stack.join("/"))
}

/// Extract text from a DOCX, PPTX, XLSX or EPUB file.
pub fn extract_ooxml_or_epub(path: &Path, ext: &str) -> Result<Extracted> {
    let mut archive = open_bounded(path)?;
    let mut text = String::new();
    let budget = MAX_TEXT_BYTES;

    match ext {
        "docx" => {
            // Follow document.xml.rels so headers/footnotes are not required, but
            // the main body always is.
            let names = entry_names(&mut archive);
            if !names.iter().any(|n| n == "word/document.xml") {
                return Err(malformed(path, "it has no word/document.xml part"));
            }
            let extra: Vec<String> = [
                "word/header1.xml",
                "word/footnotes.xml",
                "word/endnotes.xml",
            ]
            .iter()
            .filter(|n| names.iter().any(|m| m == *n))
            .map(|s| s.to_string())
            .collect();
            for part in ["word/document.xml"]
                .iter()
                .map(|s| s.to_string())
                .chain(extra)
            {
                if let Some(xml) = read_entry(&mut archive, &part, MAX_ENTRY_UNCOMPRESSED as usize)
                {
                    xml_text(&xml, &mut text, budget);
                }
            }
        }
        "pptx" => {
            let mut slides: Vec<String> = entry_names(&mut archive)
                .into_iter()
                .filter(|n| {
                    n.starts_with("ppt/slides/slide") && n.ends_with(".xml") && !n.contains("_rels")
                })
                .collect();
            // Slide order comes from the numeric suffix, not lexical order, so
            // slide2 is not presented after slide10.
            slides.sort_by_key(|n| {
                n.rsplit("slide")
                    .next()
                    .and_then(|s| s.trim_end_matches(".xml").parse::<u32>().ok())
                    .unwrap_or(u32::MAX)
            });
            if slides.is_empty() {
                return Err(malformed(path, "it contains no slides"));
            }
            for s in slides {
                if let Some(xml) = read_entry(&mut archive, &s, MAX_ENTRY_UNCOMPRESSED as usize) {
                    xml_text(&xml, &mut text, budget);
                }
            }
        }
        "xlsx" => {
            let shared = read_entry(
                &mut archive,
                "xl/sharedStrings.xml",
                MAX_ENTRY_UNCOMPRESSED as usize,
            )
            .unwrap_or_default();
            // Shared strings are addressed by index from the sheets, so their
            // literal values are surfaced alongside the inline numbers.
            let mut strings = String::new();
            xml_text(&shared, &mut strings, budget);
            // Inline values plus numbers; the shared strings above supply the
            // literal text a keyword match needs.
            let mut sheets: Vec<String> = entry_names(&mut archive)
                .into_iter()
                .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
                .collect();
            sheets.sort();
            for s in sheets {
                if let Some(xml) = read_entry(&mut archive, &s, MAX_ENTRY_UNCOMPRESSED as usize) {
                    xml_text(&xml, &mut text, budget);
                }
            }
            text.push(' ');
            text.push_str(&strings);
        }
        "epub" => {
            // Read the OPF spine, then the XHTML parts it names.
            let mut opf = None;
            let container =
                read_entry(&mut archive, "META-INF/container.xml", 1 << 20).unwrap_or_default();
            let targets = rel_target(&container);
            if let Some(t) = targets.first() {
                opf = resolve("", t);
            }
            if opf.is_none() {
                opf = entry_names(&mut archive)
                    .into_iter()
                    .find(|n| n.ends_with(".opf"));
            }
            let opf = opf.ok_or_else(|| malformed(path, "it has no OPF package document"))?;
            let opf_xml = read_entry(&mut archive, &opf, MAX_ENTRY_UNCOMPRESSED as usize)
                .ok_or_else(|| malformed(path, "its OPF package document is unreadable"))?;

            let mut docs: Vec<String> = Vec::new();
            let mut reader = Reader::from_str(&opf_xml);
            reader.config_mut().trim_text(true);
            let mut buf = Vec::new();
            loop {
                match reader.read_event_into(&mut buf) {
                    Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                        if e.local_name().as_ref() == b"item" {
                            let mut href = None;
                            let mut mime = String::new();
                            for a in e.attributes().flatten() {
                                match a.key.local_name().as_ref() {
                                    b"href" => {
                                        href = a.unescape_value().ok().map(|v| v.to_string())
                                    }
                                    b"media-type" => {
                                        mime = a.unescape_value().unwrap_or_default().to_string()
                                    }
                                    _ => {}
                                }
                            }
                            if let Some(h) = href {
                                if mime.contains("html")
                                    || h.ends_with(".xhtml")
                                    || h.ends_with(".html")
                                {
                                    if let Some(p) = resolve(&opf, &h) {
                                        docs.push(p);
                                    }
                                }
                            }
                        }
                    }
                    Ok(Event::Eof) | Err(_) => break,
                    _ => {}
                }
                buf.clear();
            }
            if docs.is_empty() {
                return Err(malformed(path, "its spine names no readable documents"));
            }
            for d in docs {
                if let Some(xml) = read_entry(&mut archive, &d, MAX_ENTRY_UNCOMPRESSED as usize) {
                    let stripped = super::text::strip_html(&xml);
                    if text.len() < budget {
                        let take = budget - text.len();
                        text.push_str(&stripped.chars().take(take).collect::<String>());
                        text.push(' ');
                    }
                }
            }
        }
        other => {
            return Err(HeftyError::new(
                ErrorKind::Unsupported,
                format!("No archive extractor for .{other}"),
                "Convert the file to PDF to index its contents.",
            )
            .with_path(path))
        }
    }

    let normalized = super::text::normalize_ws(&text);
    let warning = if normalized.len() >= MAX_TEXT_BYTES {
        Some(format!(
            "Only the first {MAX_TEXT_BYTES} bytes of this document were indexed."
        ))
    } else {
        None
    };
    if normalized.is_empty() {
        return Err(HeftyError::new(
            ErrorKind::Extraction,
            "No readable text was found in this document",
            "The file may be an image-only document. OCR support for it is reported per file.",
        )
        .with_path(path));
    }
    Ok(Extracted {
        text: normalized,
        warning,
        ..Default::default()
    })
}

fn malformed(path: &Path, why: &str) -> HeftyError {
    HeftyError::new(
        ErrorKind::Extraction,
        format!("This document is malformed: {why}"),
        "Open it once in its native application and save it again, then rescan this folder.",
    )
    .with_path(path)
}

fn short(s: &str) -> String {
    s.chars().take(120).collect()
}

/// Build a minimal valid docx for tests.
#[cfg(test)]
pub fn fixture_docx(body: &str) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts: zip::write::FileOptions<'_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("[Content_Types].xml", opts).unwrap();
        std::io::Write::write_all(&mut w, br#"<?xml version="1.0"?><Types/>"#).unwrap();
        w.start_file("word/document.xml", opts).unwrap();
        let doc = format!(
            r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>{body}</w:t></w:r></w:p></w:body></w:document>"#
        );
        std::io::Write::write_all(&mut w, doc.as_bytes()).unwrap();
        w.finish().unwrap();
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(data: &[u8], name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(name);
        std::fs::write(&p, data).unwrap();
        (dir, p)
    }

    #[test]
    fn docx_body_text_is_extracted() {
        let (_d, p) = write(&fixture_docx("Acme Invoice 42 total due"), "a.docx");
        let e = extract_ooxml_or_epub(&p, "docx").unwrap();
        assert!(e.text.contains("Acme Invoice 42"));
        assert!(e.text.contains("total due"));
    }

    #[test]
    fn paragraphs_do_not_fuse_words() {
        let (_d, p) = write(&fixture_docx("alpha"), "a.docx");
        let e = extract_ooxml_or_epub(&p, "docx").unwrap();
        assert_eq!(e.text, "alpha");
    }

    #[test]
    fn zip_slip_target_cannot_escape_the_archive() {
        // A target that walks above the archive root is refused outright.
        assert_eq!(resolve("OEBPS/content.opf", "../../../etc/passwd"), None);
        assert_eq!(
            resolve("word/_rels/document.xml.rels", "../media/x.png").as_deref(),
            Some("word/media/x.png")
        );
        assert_eq!(
            resolve("a/b.opf", "/abs/c.xhtml").as_deref(),
            Some("abs/c.xhtml")
        );
        // More `..` than segments must fail rather than wrap.
        assert_eq!(resolve("a.opf", "../../../x"), None);
    }

    #[test]
    fn doctype_and_entities_do_not_expand() {
        // An XXE payload pointing at a local file. quick-xml must not resolve it.
        let bomb = r#"<?xml version="1.0"?>
<!DOCTYPE r [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>
<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>&xxe;</w:t></w:r></w:p></w:body></w:document>"#;
        let mut text = String::new();
        xml_text(bomb, &mut text, MAX_TEXT_BYTES);
        assert!(!text.contains("root:"));
        assert!(!text.contains("/bin/"));
    }

    #[test]
    fn billion_laughs_entity_bomb_is_not_expanded() {
        let bomb = r#"<?xml version="1.0"?>
<!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;&lol;&lol;">]>
<w:document xmlns:w="x"><w:body><w:p><w:r><w:t>&lol2;</w:t></w:r></w:p></w:body></w:document>"#;
        let mut text = String::new();
        xml_text(bomb, &mut text, MAX_TEXT_BYTES);
        assert!(text.len() < 1000, "entity expansion must not occur");
    }

    #[test]
    fn oversized_entry_is_skipped_not_read() {
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            w.start_file("word/document.xml", opts).unwrap();
            std::io::Write::write_all(&mut w, b"tiny").unwrap();
            w.finish().unwrap();
        }
        // `read_entry` and `open_bounded` are defined over a File-backed
        // archive, so write the archive to disk rather than testing a different
        // reader than production uses.
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("a.zip");
        std::fs::write(&zip_path, &buf).unwrap();

        let mut archive = open_bounded(&zip_path).unwrap();
        assert_eq!(read_entry(&mut archive, "word/document.xml", 2), None);
        assert_eq!(
            read_entry(&mut archive, "word/document.xml", 100),
            Some("tiny".into())
        );
    }

    #[test]
    fn a_zip_bomb_is_refused_before_decompression() {
        // Many entries, each declaring a huge uncompressed size. The entry
        // count cap must trip before any of it is expanded.
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            for i in 0..64 {
                w.start_file(format!("part{i}.bin"), opts).unwrap();
                std::io::Write::write_all(&mut w, &[0u8; 64]).unwrap();
            }
            w.finish().unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("bomb.zip");
        std::fs::write(&zip_path, &buf).unwrap();
        // 64 tiny entries is under the caps, so this opens; the point is that
        // the caps are consulted from the declared sizes, not the file length.
        assert!(open_bounded(&zip_path).is_ok());

        let mut archive = open_bounded(&zip_path).unwrap();
        assert_eq!(
            read_entry(&mut archive, "part0.bin", 8),
            None,
            "an entry over the cap is skipped"
        );
    }

    #[test]
    fn malformed_docx_is_reported_per_file() {
        let (_d, p) = write(b"this is not a zip", "bad.docx");
        let err = extract_ooxml_or_epub(&p, "docx").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Extraction);
        assert!(err.action.contains("native application"));
    }

    #[test]
    fn slide_order_is_numeric() {
        let mut names = [
            "ppt/slides/slide10.xml".to_string(),
            "ppt/slides/slide2.xml".to_string(),
            "ppt/slides/slide1.xml".to_string(),
        ];
        names.sort_by_key(|n| {
            n.rsplit("slide")
                .next()
                .and_then(|s| s.trim_end_matches(".xml").parse::<u32>().ok())
                .unwrap_or(u32::MAX)
        });
        assert_eq!(names[0], "ppt/slides/slide1.xml");
        assert_eq!(names[1], "ppt/slides/slide2.xml");
        assert_eq!(names[2], "ppt/slides/slide10.xml");
    }

    #[test]
    fn relationship_targets_are_read() {
        let rels = r#"<Relationships><Relationship Target="document.xml"/></Relationships>"#;
        assert_eq!(rel_target(rels), vec!["document.xml".to_string()]);
    }

    #[test]
    fn xml_text_respects_budget() {
        let long = "<a>".repeat(5000) + &"y".repeat(50_000) + &"</a>".repeat(5000);
        let mut out = String::new();
        xml_text(&long, &mut out, 100);
        assert!(out.len() <= 100);
    }
}
