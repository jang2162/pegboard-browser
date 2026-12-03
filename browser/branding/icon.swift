// Draws the Pegboard app icon as a PNG: a rounded board with a grid of holes and one peg.
// Follows the macOS icon grid (an 824/1024 body with an outer margin and a soft shadow).
// Small sizes (under 64 px) use a 3 x 3 grid and larger holes so the shape still reads at 16 px.
// Usage: swift icon.swift <size> <out.png>
//        swift icon.swift logo <width> <height> <dark|white> <out.png>
// The second form draws a logo with the name, for the web UI (make-icons.sh): the icon at
// <height> px on the left and "Pegboard" after it, in dark grey (light pages) or white (dark
// pages), fitted into <width>.
//        swift icon.swift mono <size> <out.png>
// The third form draws vector-logos.py's monochrome logo (the board with the holes cut out, the
// peg's head in a wider hole) in dark grey, for a tab icon Chromium recolours to fit the theme
// (the new tab page's IDR_NTP_FAVICON).
import AppKit

let args = CommandLine.arguments
func usage() -> Never {
    FileHandle.standardError.write(
        "usage: icon.swift <size> <out.png> | logo <width> <height> <dark|white> <out.png> | mono <size> <out.png>\n"
            .data(using: .utf8)!)
    exit(2)
}
let width: Int
let height: Int
var nameColor: NSColor? = nil
var mono = false
let out: String
if args.count == 3, let size = Int(args[1]) {
    (width, height, out) = (size, size, args[2])
} else if args.count == 4, args[1] == "mono", let size = Int(args[2]) {
    mono = true
    (width, height, out) = (size, size, args[3])
} else if args.count == 6, args[1] == "logo", let w = Int(args[2]), let h = Int(args[3]),
    args[4] == "dark" || args[4] == "white"
{
    (width, height, out) = (w, h, args[5])
    nameColor = args[4] == "dark"
        ? NSColor(srgbRed: 95 / 255, green: 99 / 255, blue: 104 / 255, alpha: 1) : .white
} else {
    usage()
}
let size = height
let s = CGFloat(size)
guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
    bytesPerRow: 0, bitsPerPixel: 0)
else { exit(1) }

// The monochrome logo: vector-logos.py's geometry on its 24-unit grid (y down there, up here),
// one even-odd path, written and done.
if mono {
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let k = s / 24
    func at(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> NSRect {
        NSRect(x: (x - r) * k, y: (24 - y - r) * k, width: 2 * r * k, height: 2 * r * k)
    }
    let path = NSBezierPath(roundedRect: NSRect(x: 2 * k, y: 2 * k, width: 20 * k, height: 20 * k),
                            xRadius: 4.5 * k, yRadius: 4.5 * k)
    let grid: [CGFloat] = [6.8, 12, 17.2]
    for y in grid { for x in grid where !(x == 17.2 && y == 6.8) { path.appendOval(in: at(x, y, 1.7)) } }
    path.appendOval(in: at(17.2, 6.8, 2.8))
    path.appendOval(in: at(17.2, 6.8, 1.7))
    path.windingRule = .evenOdd
    NSColor(srgbRed: 95 / 255, green: 99 / 255, blue: 104 / 255, alpha: 1).setFill()
    path.fill()
    NSGraphicsContext.restoreGraphicsState()
    guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
    try png.write(to: URL(fileURLWithPath: out))
    exit(0)
}

func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: r / 255, green: g / 255, blue: b / 255, alpha: a)
}

func circle(_ c: NSPoint, _ r: CGFloat) -> NSBezierPath {
    NSBezierPath(ovalIn: NSRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
}

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
NSGraphicsContext.current?.imageInterpolation = .high

// The board: 824/1024 of the canvas, centred, continuous-looking corners.
let small = size < 64
let inset = s * (small ? 60 : 100) / 1024
let body = NSRect(x: inset, y: inset * 1.15, width: s - 2 * inset, height: s - 2 * inset)
let w = body.width
let board = NSBezierPath(roundedRect: body, xRadius: w * 0.225, yRadius: w * 0.225)

NSGraphicsContext.saveGraphicsState()
let shadow = NSShadow()
shadow.shadowColor = NSColor.black.withAlphaComponent(0.28)
shadow.shadowOffset = NSSize(width: 0, height: -s * 0.012)
shadow.shadowBlurRadius = s * 0.025
shadow.set()
rgb(232, 120, 40).setFill()
board.fill()
NSGraphicsContext.restoreGraphicsState()
NSGradient(starting: rgb(250, 160, 72), ending: rgb(222, 98, 30))!.draw(in: board, angle: -90)

// The holes.
let n = small ? 3 : 4
let margin = w * (small ? 0.24 : 0.19)
let step = (w - 2 * margin) / CGFloat(n - 1)
let holeR = w * (small ? 0.085 : 0.05)
func centre(_ i: Int, _ j: Int) -> NSPoint {
    NSPoint(x: body.minX + margin + CGFloat(i) * step, y: body.minY + margin + CGFloat(j) * step)
}
let peg = (n - 1, n - 1)  // the top right hole holds the peg
for i in 0..<n {
    for j in 0..<n where (i, j) != peg {
        let c = centre(i, j)
        if !small {
            rgb(255, 214, 160, 0.55).setFill()  // a lit lower rim
            circle(NSPoint(x: c.x, y: c.y - holeR * 0.18), holeR).fill()
        }
        rgb(110, 42, 8).setFill()
        circle(c, holeR).fill()
    }
}

// The peg: a short shaft out of its hole toward the viewer (down and left), a round head.
let hole = centre(peg.0, peg.1)
let headR = w * (small ? 0.12 : 0.078)
let head = NSPoint(x: hole.x - step * 0.36, y: hole.y - step * 0.36)
rgb(110, 42, 8).setFill()
circle(hole, holeR).fill()

NSGraphicsContext.saveGraphicsState()
let pegShadow = NSShadow()
pegShadow.shadowColor = NSColor.black.withAlphaComponent(0.35)
pegShadow.shadowOffset = NSSize(width: w * 0.03, height: -w * 0.03)
pegShadow.shadowBlurRadius = w * 0.03
pegShadow.set()
let shaft = NSBezierPath()
shaft.move(to: hole)
shaft.line(to: head)
shaft.lineWidth = holeR * (small ? 1.3 : 1.6)
shaft.lineCapStyle = .round
rgb(236, 236, 240).setStroke()
shaft.stroke()
rgb(255, 255, 255).setFill()
circle(head, headR).fill()
NSGraphicsContext.restoreGraphicsState()

let headPath = circle(head, headR)
NSGradient(starting: rgb(255, 255, 255), ending: rgb(214, 216, 226))!.draw(in: headPath, angle: -60)
if !small {
    rgb(196, 198, 210).setStroke()
    headPath.lineWidth = w * 0.006
    headPath.stroke()
}


// The name, after the icon: as large as fits, centred on the icon's height.
if let color = nameColor {
    let gap = s * 0.2
    let room = CGFloat(width) - s - gap
    var fontSize = s * 0.62
    func name(_ size: CGFloat) -> NSAttributedString {
        NSAttributedString(string: "Pegboard", attributes: [
            .font: NSFont.systemFont(ofSize: size, weight: .regular),
            .foregroundColor: color,
        ])
    }
    while name(fontSize).size().width > room && fontSize > 1 { fontSize -= 0.25 }
    let text = name(fontSize)
    let font = NSFont.systemFont(ofSize: fontSize, weight: .regular)
    // Centre the x-height band, as a wordmark's lower-case letters sit.
    let baseline = (s - font.xHeight) / 2
    text.draw(at: NSPoint(x: s + gap, y: baseline + font.descender))
}

NSGraphicsContext.restoreGraphicsState()
guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
try png.write(to: URL(fileURLWithPath: out))
