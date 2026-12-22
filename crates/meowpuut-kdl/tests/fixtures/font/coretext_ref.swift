// CoreText reference for the C9 SDF atlas test: draws each "<codepoint> <x> <baseline>" line of the spec file with
// CTFontDrawGlyphs into a white-on-black 8-bit canvas (top-left origin) and writes the raw bytes.
// usage: swift coretext_ref.swift <font file> <postscript name> <size px> <width> <height> <spec file> <out file>
import CoreGraphics
import CoreText
import Foundation

let a = CommandLine.arguments
let url = URL(fileURLWithPath: a[1]) as CFURL
let size = CGFloat(Double(a[3])!)
let (w, h) = (Int(a[4])!, Int(a[5])!)
let descriptors = CTFontManagerCreateFontDescriptorsFromURL(url) as! [CTFontDescriptor]
let wanted = a[2]
guard let desc = descriptors.first(where: {
    (CTFontDescriptorCopyAttribute($0, kCTFontNameAttribute) as? String) == wanted
}) else { fatalError("no face named \(wanted)") }
let font = CTFontCreateWithFontDescriptor(desc, size, nil)

var pixels = [UInt8](repeating: 0, count: w * h)
pixels.withUnsafeMutableBytes { raw in
    let ctx = CGContext(data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w,
                        space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.setAllowsFontSmoothing(false)
    ctx.setShouldSmoothFonts(false)
    ctx.setAllowsFontSubpixelPositioning(true)
    ctx.setShouldSubpixelPositionFonts(true)
    ctx.setAllowsFontSubpixelQuantization(false)
    ctx.setFillColor(gray: 1, alpha: 1)
    for line in try! String(contentsOfFile: a[6], encoding: .utf8).split(separator: "\n") {
        let f = line.split(separator: " ")
        let scalar = UnicodeScalar(UInt32(f[0])!)!
        var chars = Array(String(Character(scalar)).utf16)
        var glyphs = [CGGlyph](repeating: 0, count: chars.count)
        guard CTFontGetGlyphsForCharacters(font, &chars, &glyphs, chars.count) else { continue }
        var pos = [CGPoint(x: CGFloat(Double(f[1])!), y: CGFloat(h) - CGFloat(Double(f[2])!))]
        CTFontDrawGlyphs(font, glyphs, &pos, 1, ctx)
    }
}
try! Data(pixels).write(to: URL(fileURLWithPath: a[7]))
