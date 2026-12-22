import Foundation
import Metal

// mdlrender render <in.mdl> <out.png> <scale> [key=value ...]   (clock dark return space key letter delete pick mode appear dismiss hit=x,y,age_ms)
// mdlrender ssim <a.png> <b.png>
let a = CommandLine.arguments
guard a.count >= 4 else { print("usage"); exit(2) }
if a[1] == "ssim" {
    let x = try Mdl1Conformance.loadPng(url: URL(fileURLWithPath: a[2]))
    let y = try Mdl1Conformance.loadPng(url: URL(fileURLWithPath: a[3]))
    let m = Mdl1Conformance.compare(actual: x, reference: y)
    print(String(format: "ssim %.4f maxdiff %d over2pct %.3f", m.fullSsim, m.maxChannelDiff, m.pixelsOverTol2Pct))
    exit(0)
}
let data = try Data(contentsOf: URL(fileURLWithPath: a[2]))
let scale = Float(a[4])!
var fs = Mdl1FrameState()
for kv in a.dropFirst(5) {
    let p = kv.split(separator: "=", maxSplits: 1).map(String.init)
    switch p[0] {
    case "clock": fs.clockMs = Float(p[1])!
    case "dark": fs.dark = Float(p[1])!
    case "return": fs.returnAgeMs = Float(p[1])!
    case "space": fs.spaceAgeMs = Float(p[1])!
    case "key": fs.keyAgeMs = Float(p[1])!
    case "letter": fs.letterAgeMs = Float(p[1])!
    case "delete": fs.deleteAgeMs = Float(p[1])!
    case "pick": fs.pickAgeMs = Float(p[1])!
    case "mode": fs.modeAgeMs = Float(p[1])!
    case "appear": fs.appearAgeMs = Float(p[1])!
    case "dismiss": fs.dismissAgeMs = Float(p[1])!
    case "hit":
        let v = p[1].split(separator: ",").map { Float($0)! }
        fs.recentHits.0 = Mdl1HitEvent(normX: v[0], normY: v[1], ageMs: v[2], keyIndex: 0)
    default: print("unknown \(p[0])"); exit(2)
    }
}
let list = try Mdl1Decoder.decode(data)
guard let dev = MTLCreateSystemDefaultDevice() else { print("no metal"); exit(3) }
let ctx = try Mdl1MetalContext(device: dev)
let rep = try Mdl1MetalReplayer(context: ctx)
let w = Int((list.header.viewWidth * scale).rounded()), h = Int((list.header.viewHeight * scale).rounded())
// Theme shaders compile on a background queue; the first frames skip the op (HOSTS.md 6.7): render until it is ready.
for _ in 0..<2 { _ = try rep.renderOffscreen(drawList: list, pixelWidth: w, pixelHeight: h, time: fs.clockMs / 1000, frameState: fs); Thread.sleep(forTimeInterval: 1.0) }
let img = try rep.renderOffscreen(drawList: list, pixelWidth: w, pixelHeight: h, time: fs.clockMs / 1000, frameState: fs)
try Mdl1Conformance.savePng(img, to: URL(fileURLWithPath: a[3]))
print("ok \(w)x\(h)")
