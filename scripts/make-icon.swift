// Draws the QuickCrop logo. Usage: swift scripts/make-icon.swift packaging/logo.png
import AppKit
let n = 1024
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: n, pixelsHigh: n, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> NSColor { NSColor(deviceRed: r / 255, green: g / 255, blue: b / 255, alpha: a) }
func shadow(_ color: NSColor, _ blur: CGFloat, _ dy: CGFloat) { let s = NSShadow(); s.shadowColor = color; s.shadowBlurRadius = blur; s.shadowOffset = NSSize(width: 0, height: dy); s.set() }

// Tile, on Apple's 824 px icon grid
let tile = NSBezierPath(roundedRect: NSRect(x: 100, y: 100, width: 824, height: 824), xRadius: 186, yRadius: 186)
NSGraphicsContext.saveGraphicsState()
shadow(rgb(0, 0, 0, 0.3), 24, -12); rgb(60, 60, 220).setFill(); tile.fill()
NSGraphicsContext.restoreGraphicsState()
NSGraphicsContext.saveGraphicsState()
tile.addClip()
NSGradient(colors: [rgb(74, 58, 255), rgb(0, 132, 255), rgb(0, 214, 230)])!.draw(in: tile.bounds, angle: 60)
NSGradient(starting: rgb(255, 255, 255, 0.22), ending: rgb(255, 255, 255, 0))!.draw(in: NSRect(x: 100, y: 512, width: 824, height: 412), angle: -90)
NSGraphicsContext.restoreGraphicsState()

// Interlocking crop marks
shadow(rgb(10, 20, 90, 0.35), 22, -8)
NSColor.white.setStroke()
for points in [[(362, 800), (362, 362), (800, 362)], [(662, 224), (662, 662), (224, 662)]] {
    let p = NSBezierPath(); p.lineWidth = 64; p.lineCapStyle = .round; p.lineJoinStyle = .round
    p.move(to: NSPoint(x: points[0].0, y: points[0].1)); points.dropFirst().forEach { p.line(to: NSPoint(x: $0.0, y: $0.1)) }
    p.stroke()
}
// Bolt: fast. Scaled about the centre to leave air inside the frame.
let bolt = NSBezierPath()
for (i, p) in [(540, 624), (436, 498), (504, 498), (484, 400), (588, 526), (520, 526)].enumerated() {
    let q = NSPoint(x: 512 + (CGFloat(p.0) - 512) * 0.88, y: 512 + (CGFloat(p.1) - 512) * 0.88)
    i == 0 ? bolt.move(to: q) : bolt.line(to: q)
}
bolt.close()
NSShadow().set()
bolt.lineJoinStyle = .round; bolt.lineWidth = 14
rgb(255, 214, 10).set(); bolt.stroke(); bolt.fill()
NSGraphicsContext.current!.flushGraphics()
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
