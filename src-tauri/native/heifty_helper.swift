// Native macOS helpers: Vision OCR and ImageIO metadata.
//
// Built as a helper binary by build.rs on macOS only. Invoked as
//   helper <path> <ocr|heif>
// and writes one JSON object to stdout. Never invoked on other platforms, and
// never invoked through a shell, so a filename cannot become a command.
//
// Modes:
//   ocr   -> { "text": "...", "width": n, "height": n, "truncated": bool }
//   heif  -> { "width": n, "height": n }
//
// Failures go to stderr as { "error": "..." } with a non-zero exit.

import Foundation
import Vision
import ImageIO
import CoreGraphics

// Refuse inputs larger than this before decoding, matching the Rust side.
let maxInputBytes: UInt64 = 64 * 1024 * 1024
// Cap on recognised text, so a poster-sized scan cannot exhaust memory.
let maxTextChars = 200_000

func emit(_ object: [String: Any]) -> Int32 {
    guard let data = try? JSONSerialization.data(withJSONObject: object, options: []),
          let json = String(data: data, encoding: .utf8) else {
        FileHandle.standardError.write(Data("{\"error\":\"could not encode response\"}".utf8))
        return 2
    }
    print(json)
    return 0
}

func fail(_ message: String) -> Int32 {
    let escaped = message.replacingOccurrences(of: "\"", with: "'")
    FileHandle.standardError.write(Data("{\"error\":\"\(escaped)\"}".utf8))
    return 1
}

// ImageIO reads metadata for every format the platform supports, including HEIC.
func dimensions(_ src: CGImageSource?) -> (Int?, Int?) {
    guard let src else { return (nil, nil) }
    guard let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any] else {
        return (nil, nil)
    }
    return (props[kCGImagePropertyPixelWidth] as? Int, props[kCGImagePropertyPixelHeight] as? Int)
}

func run(_ args: [String]) -> Int32 {
    guard args.count >= 3 else {
        return fail("usage: helper <path> <ocr|heif>")
    }
    let path = args[1]
    let mode = args[2]

    guard let attrs = try? FileManager.default.attributesOfItem(atPath: path),
          let size = attrs[.size] as? UInt64 else {
        return fail("cannot stat input")
    }
    if size > maxInputBytes {
        return fail("input exceeds size limit")
    }

    let url = URL(fileURLWithPath: path)
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
        return fail("unreadable or unsupported image format")
    }
    let (w, h) = dimensions(source)

    if mode == "heif" {
        guard let width = w, let height = h else {
            return fail("no image dimensions available")
        }
        return emit(["width": width, "height": height])
    }

    guard mode == "ocr" else {
        return fail("unknown mode")
    }

    guard let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
        return fail("could not decode image")
    }

    // Accurate recognition is deliberate: indexing is not latency critical,
    // and interactive previews never OCR.
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    request.recognitionLanguages = ["en-US"]

    do {
        try VNImageRequestHandler(cgImage: cgImage, options: [:]).perform([request])
    } catch {
        return fail("vision request failed: \(error.localizedDescription)")
    }

    var lines: [String] = []
    var total = 0
    var truncated = false
    for observation in request.results ?? [] {
        guard let candidate = observation.topCandidates(1).first else { continue }
        total += candidate.string.count
        if total > maxTextChars {
            truncated = true
            break
        }
        lines.append(candidate.string)
    }

    return emit([
        "text": lines.joined(separator: "\n"),
        "width": w as Any,
        "height": h as Any,
        "truncated": truncated,
    ])
}

exit(run(CommandLine.arguments))
