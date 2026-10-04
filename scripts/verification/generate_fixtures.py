"""Create original, non-personal local search fixtures without overwriting files."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import zipfile

from PIL import Image, ImageDraw, ImageFont


def write_pdf(path: Path) -> None:
    lines = [
        "INVOICE ARCTIC-4821",
        "Example Workshop - fictional verification fixture",
        "Description: blue office chair",
        "Total: USD 246.80",
        "Invoice date: 2026-10-04",
    ]
    operators = ["BT /F1 18 Tf 50 750 Td"]
    for index, line in enumerate(lines):
        if index:
            operators.append("0 -30 Td")
        operators.append(f"({line}) Tj")
    operators.append("ET")
    stream = "\n".join(operators).encode("ascii")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Length " + str(len(stream)).encode() + b" >>\nstream\n" + stream + b"\nendstream",
    ]
    result = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    for number, obj in enumerate(objects, 1):
        offsets.append(len(result))
        result.extend(f"{number} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(result)
    result.extend(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    for offset in offsets[1:]:
        result.extend(f"{offset:010d} 00000 n \n".encode())
    result.extend(
        f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    )
    path.write_bytes(result)


def write_docx(path: Path) -> None:
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        archive.writestr(
            "[Content_Types].xml",
            '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
        )
        archive.writestr(
            "_rels/.rels",
            '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
        )
        archive.writestr(
            "word/document.xml",
            '<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>PROJECT ORCHID-7392</w:t></w:r></w:p><w:p><w:r><w:t>The delivery contains a blue chair and a red desk lamp. Payment is due in thirty days.</w:t></w:r></w:p><w:sectPr/></w:body></w:document>',
        )


def find_font(size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = [
        Path("/System/Library/Fonts/Supplemental/Arial.ttf"),
        Path("/System/Library/Fonts/Helvetica.ttc"),
        Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        Path("C:/Windows/Fonts/arial.ttf"),
    ]
    for candidate in candidates:
        if candidate.is_file():
            return ImageFont.truetype(str(candidate), size)
    return ImageFont.load_default(size=size)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=Path(".local/fixtures"))
    args = parser.parse_args()
    project = Path(__file__).resolve().parents[2]
    output = args.output.resolve()
    if not output.is_relative_to(project):
        parser.error("Fixture output must remain inside this project/worktree.")
    if output.exists() and any(output.iterdir()):
        parser.error("Refusing to overwrite a nonempty fixture directory; verify or choose a fresh path.")
    library = output / "library"
    library.mkdir(parents=True)

    for name, color, shape in [
        ("visual-001.png", "#d81830", "circle"),
        ("visual-002.png", "#166fe5", "square"),
    ]:
        image = Image.new("RGB", (640, 640), "white")
        draw = ImageDraw.Draw(image)
        if shape == "circle":
            draw.ellipse((120, 120, 520, 520), fill=color)
        else:
            draw.rectangle((120, 120, 520, 520), fill=color)
        image.save(library / name)

    invoice = Image.new("RGB", (1200, 800), "white")
    draw = ImageDraw.Draw(invoice)
    for y, text in [
        (80, "INVOICE SCREENSHOT-9157"),
        (200, "Example Workshop"),
        (320, "Blue office chair"),
        (440, "TOTAL USD 246.80"),
    ]:
        draw.text((70, y), text, font=find_font(48), fill="black")
    invoice.save(library / "scanned-invoice.png")
    write_pdf(library / "invoice-arctic.pdf")
    write_docx(library / "project-orchid.docx")
    (library / "field-notes.md").write_text(
        "# FIELDNOTE-6028\n\nA botanical garden contains yellow sunflowers beside a pond.\n",
        encoding="utf-8",
    )
    (library / "empty.txt").write_text("", encoding="utf-8")
    (library / "malformed.pdf").write_bytes(b"This is deliberately not a PDF.")

    outside = output / "not-selected"
    outside.mkdir()
    (outside / "private-test.txt").write_text("DO-NOT-INDEX-7731", encoding="utf-8")
    symlink_created = False
    try:
        (library / "escape.txt").symlink_to(outside / "private-test.txt")
        symlink_created = True
    except OSError:
        pass

    digests = {
        path.name: hashlib.sha256(path.read_bytes()).hexdigest()
        for path in sorted(library.iterdir())
        if path.is_file() and not path.is_symlink()
    }
    manifest = {
        "library": str(library),
        "source": "Original generated fixtures; no personal files or external assets.",
        "sha256": digests,
        "symlinkEscapeFixtureCreated": symlink_created,
        "expectedQueries": [
            {"query": "a red circle on a white background", "file": "visual-001.png", "requires": "real visual inference; words absent from filename and OCR"},
            {"query": "SCREENSHOT-9157", "file": "scanned-invoice.png", "requires": "real OCR"},
            {"query": "ARCTIC-4821", "file": "invoice-arctic.pdf", "requires": "PDF extraction"},
            {"query": "ORCHID-7392", "file": "project-orchid.docx", "requires": "DOCX extraction"},
            {"query": "DO-NOT-INDEX-7731", "mustNotMatch": True, "requires": "selected-root safety"},
        ],
    }
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"fixtureRoot": str(output), "library": str(library), "originalFiles": len(digests)}))


if __name__ == "__main__":
    main()
