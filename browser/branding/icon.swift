// Draws an SVG as a PNG of the given pixel size, for make-icons.sh. The drawing keeps its
// proportions: it is as large as fits, at the left, centred from top to bottom (a logo with its
// name in a wider canvas). The rest stays clear.
// Usage: icon <in.svg> <width> <height> <out.png>
//
// AppKit draws the SVG. It ignores paint-order and draws a mask as a coarse bitmap, so the SVGs
// given here are the flat ones of `vector-logos.py --flat`, never the sources themselves.
import AppKit

let args = CommandLine.arguments
guard args.count == 5, let width = Int(args[2]), let height = Int(args[3]), width > 0, height > 0
else {
    FileHandle.standardError.write("usage: icon <in.svg> <width> <height> <out.png>\n".data(using: .utf8)!)
    exit(2)
}
guard let image = NSImage(contentsOf: URL(fileURLWithPath: args[1])), image.size.width > 0,
    image.size.height > 0
else {
    FileHandle.standardError.write("error: cannot read \(args[1])\n".data(using: .utf8)!)
    exit(1)
}
guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8,
    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
    bytesPerRow: 0, bitsPerPixel: 0)
else { exit(1) }

let (w, h) = (CGFloat(width), CGFloat(height))
let scale = min(w / image.size.width, h / image.size.height)
let fitted = NSSize(width: image.size.width * scale, height: image.size.height * scale)
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
image.draw(in: NSRect(x: 0, y: (h - fitted.height) / 2, width: fitted.width, height: fitted.height))
NSGraphicsContext.restoreGraphicsState()
guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
try png.write(to: URL(fileURLWithPath: args[4]))
