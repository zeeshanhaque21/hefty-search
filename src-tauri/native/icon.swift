// Generates the original application icon.
//
// This draws the icon in code. It does not read, embed or reproduce any
// reference-application asset.
//
//   swiftc -O native/icon.swift -o $OUT_DIR/icon_generator
//   icon_generator $OUT_DIR/icon.icns
//
// Writes icon.icns next to the executable.

import Foundation
import AppKit

let size: CGFloat = 1024

/// Draws the full artwork in the current graphics context, in a 1024x1024 space.
func drawArtwork() {
    // Rounded-square body with a vertical gradient, drawn from scratch.
    let rect = NSRect(x: 64, y: 64, width: size - 128, height: size - 128)
    let body = NSBezierPath(roundedRect: rect, xRadius: 220, yRadius: 220)
    let gradient = NSGradient(colors: [
        NSColor(calibratedRed: 0.29, green: 0.42, blue: 0.98, alpha: 1.0),
        NSColor(calibratedRed: 0.49, green: 0.24, blue: 0.90, alpha: 1.0),
    ])!
    gradient.draw(in: body, angle: -90)

    // Inner highlight for depth.
    let sheen = NSBezierPath(roundedRect: rect.insetBy(dx: 26, dy: 26), xRadius: 200, yRadius: 200)
    NSColor(calibratedWhite: 1.0, alpha: 0.14).setFill()
    sheen.fill()

    // Magnifier: ring, handle, and bars suggesting indexed text lines.
    let center = NSPoint(x: size / 2 - 30, y: size / 2 + 40)
    let radius: CGFloat = 250

    let ring = NSBezierPath()
    ring.appendArc(withCenter: center, radius: radius, startAngle: 0, endAngle: 360)
    ring.lineWidth = 74
    ring.lineCapStyle = .round
    NSColor.white.setStroke()
    ring.stroke()

    let handle = NSBezierPath()
    handle.move(to: NSPoint(x: center.x + radius * 0.68, y: center.y - radius * 0.68))
    handle.line(to: NSPoint(x: center.x + radius * 1.28, y: center.y - radius * 1.28))
    handle.lineWidth = 78
    handle.lineCapStyle = .round
    NSColor.white.setStroke()
    handle.stroke()

    for i in 0..<3 {
        let bar = NSBezierPath(roundedRect: NSRect(
            x: center.x - 150,
            y: center.y + 70 - CGFloat(i) * 62,
            width: 300 - CGFloat(i) * 70,
            height: 30
        ), xRadius: 15, yRadius: 15)
        NSColor(calibratedWhite: 1.0, alpha: i == 0 ? 0.95 : 0.6).setFill()
        bar.fill()
    }
}

/// Render the artwork at an arbitrary edge length.
func renderPng(edge: Int) -> Data? {
    let target = NSSize(width: edge, height: edge)
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: edge,
        pixelsHigh: edge,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    rep.size = target
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    // The artwork is authored at 1024pt; scale it into the requested box.
    if let ctx = NSGraphicsContext.current?.cgContext {
        let scale = CGFloat(edge) / size
        ctx.saveGState()
        ctx.scaleBy(x: scale, y: scale)
        drawArtwork()
        ctx.restoreGState()
    } else {
        drawArtwork()
    }
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])
}

guard let outPath = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : nil else {
    FileHandle.standardError.write("usage: icon_generator <out.icns>\n".data(using: .utf8)!)
    exit(1)
}

// ICNS is a length-prefixed container of typed PNG payloads. Building it
// directly avoids depending on iconutil and its temporary iconset directory.
let variants: [(String, Int)] = [
    ("icp4", 16), ("icp5", 32), ("icp6", 64),
    ("ic07", 128), ("ic08", 256), ("ic09", 512), ("ic10", 1024),
]

var body = Data()
for (type, edge) in variants {
    guard let png = renderPng(edge: edge) else {
        FileHandle.standardError.write("failed to render \(edge)px\n".data(using: .utf8)!)
        exit(1)
    }
    // Chunk layout is type, then big-endian length covering type plus payload.
    body.append(contentsOf: Array(type.utf8))
    var length = UInt32(png.count + 4).bigEndian
    withUnsafeBytes(of: &length) { body.append(contentsOf: $0) }
    body.append(png)
}

var total = UInt32(body.count + 8).bigEndian
var out = Data()
out.append(contentsOf: Array("icns".utf8))
withUnsafeBytes(of: &total) { out.append(contentsOf: $0) }
out.append(body)

try out.write(to: URL(fileURLWithPath: outPath))
