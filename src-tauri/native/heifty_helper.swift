// Native macOS helpers: Vision OCR and ImageIO HEIC metadata.
//
// Built as a helper binary by build.rs on macOS only. Invoked with a file path
// as argv[1] and a mode as argv[2]; writes one JSON object to stdout. Never
// invoked on other platforms.
//
// Modes:
//   ocr      -> { "text": "...", "width": n, "height": n, "truncated": bool }
//   heif     -> { "width": n, "height": n }
//
// Errors go to stderr as { "error": "..." } with a non-zero exit.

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
        FileHandle.standardError.write("{\"error\":\"could not encode response\"}".data(using: .utf8)!)
        return 2
    }
    print(json)
    return 0
}

func fail(_ message: String) -> Int32 {
    FileHandle.standardError.write("{\"error\":\"\(message.replacingOccurrences(of: "\"", with: "'"))\"}".data(using: .utf8)!)
    return 1
}

let args = CommandLine.arguments
guard args.count >= 3 else {
    return fail("usage: helper <path> <ocr|heif>")
}
let path = args[1]
let mode = args[2]
let url = URL(fileURLWithPath: path)

guard let attrs = try? FileManager.default.attributesOfItem(atPath: path),
      let size = attrs[.size] as? UInt64 else {
    return fail("cannot stat input")
}
if size > maxInputBytes {
    return fail("input exceeds size limit")
}

// ImageIO metadata works for every format the platform supports, including HEIC.
func dimensions(_ src: CGImageSource?) -> (Int?, Int?) {
    guard let src else { return (nil, nil) }
    guard let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any] else {
        return (nil, nil)
    }
    let w = props[kCGImagePropertyPixelWidth] as? Int
    let h = props[kCGImagePropertyPixelHeight] as? Int
    return (w, h)
}

guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
    return fail("unreadable or unsupported image format")
}
let (w, h) = dimensions(source)

if mode == "heif" {
    if w == nil || h == nil {
        return fail("no image dimensions available")
    }
    return emit(["width": w!, "height": h!])
}

guard mode == "ocr" else {
    return fail("unknown mode")
}

// Recognise text. VNRecognizeTextRequest handles screenshots and scanned
// invoices; the accurate path is deliberate because indexing is not latency
// critical, while interactive previews are not OCR'd at all.
guard let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    return fail("could not decode image")
}

let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.usesLanguageCorrection = true
request.recognitionLanguages = ["en-US"]

let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
do {
    try handler.perform([request])
} catch {
    return fail("vision request failed: \(error.localizedDescription)")
}

var lines: [String] = []
var total = 0
var truncated = false
if let observations = request.results {
    for observation in observations {
        guard let candidate = observation.topCandidates(1).first else { continue }
        let text = candidate.string
        total += text.count
        if total > maxTextChars {
            truncated = true
            break
        }
        lines.append(text)
    }
}

return emit([
    "text": lines.joined(separator: "\n"),
    "width": w as Any,
    "height": h as Any,
    "truncated": truncated,
])
