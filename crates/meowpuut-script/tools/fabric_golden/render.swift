// Fabric golden render on the Mac GPU (README.md): every `<src>/*.metal` fabric
// through Metal (the reference), `*.glsl` and `*.agsl` through hardware OpenGL 4.1
// (Apple's GL runs on the same GPU; a text shim maps the dialects, as in the L2
// emitter's check), on the 128x64 grid of README.md, saved as `<out>/<name>.<target>.png`.
// Then each `<name>.{agsl,glsl,godot}.png` is compared with `<name>.msl.png`;
// exit 1 when any channel differs by more than 2/255.
// Usage: swift render.swift <src dir> <out dir>
import Foundation
import Metal
import OpenGL.GL3
import ImageIO
import UniformTypeIdentifiers

let W = 128, H = 64, TOL = 2
let args = CommandLine.arguments
let src = URL(fileURLWithPath: args[1]), out = URL(fileURLWithPath: args[2])
let fm = FileManager.default
let names = try fm.contentsOfDirectory(atPath: src.path).filter { $0.hasSuffix(".metal") }
    .map { String($0.dropLast(6)) }.sorted()

func fail(_ msg: String) -> Never { FileHandle.standardError.write((msg + "\n").data(using: .utf8)!); exit(2) }

func savePNG(_ rgba: [UInt8], _ url: URL) {
    let cs = CGColorSpace(name: CGColorSpace.sRGB)!
    let provider = CGDataProvider(data: Data(rgba) as CFData)!
    let img = CGImage(width: W, height: H, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: W * 4, space: cs,
                      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue), provider: provider,
                      decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
    let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil)
    guard CGImageDestinationFinalize(dest) else { fail("write \(url.path)") }
}

/// Raw RGBA8 of a PNG, unpremultiplied as stored (every golden pixel is opaque or compared as such).
func loadPNG(_ url: URL) -> [UInt8] {
    guard let s = CGImageSourceCreateWithURL(url as CFURL, nil), let img = CGImageSourceCreateImageAtIndex(s, 0, nil),
          img.width == W, img.height == H else { fail("read \(url.path)") }
    var px = [UInt8](repeating: 0, count: W * H * 4)
    let ctx = CGContext(data: &px, width: W, height: H, bitsPerComponent: 8, bytesPerRow: W * 4,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(img, in: CGRect(x: 0, y: 0, width: W, height: H))
    return px
}

// The grid of README.md, once per dialect.
let metalKernel = """
kernel void mew_golden(texture2d<float, access::write> o [[texture(0)]], uint2 gid [[thread_position_in_grid]]) {
    float2 p = float2(gid);
    float i = fmod(p.x, 64.0); float j = p.y;
    float2 uv = (float2(i, j) + 0.5) * 0.125; float2 puv = (float2(i, j) + 0.5) / 64.0;
    float side = i >= 48.0 ? 1.0 : 0.0; float cat = j >= 48.0 ? 1.0 : 0.0;
    float4 c;
    if (p.x < 64.0) { c = mew_fabric_color(uv, puv, 0.0, side, cat); }
    else { float h = mew_fabric_relief(uv, puv, 0.0, side, cat); c = float4(h, h, h, 1.0); }
    o.write(c, gid);
}
"""
let glMain = """
out vec4 mew_o;
void main() {
    vec2 p = floor(gl_FragCoord.xy);
    float i = mod(p.x, 64.0); float j = p.y;
    vec2 uv = (vec2(i, j) + 0.5) * 0.125; vec2 puv = (vec2(i, j) + 0.5) / 64.0;
    float side = i >= 48.0 ? 1.0 : 0.0; float cat = j >= 48.0 ? 1.0 : 0.0;
    if (p.x < 64.0) { mew_o = mew_fabric_color(uv, puv, 0.0, side, cat); }
    else { float h = mew_fabric_relief(uv, puv, 0.0, side, cat); mew_o = vec4(h, h, h, 1.0); }
}
"""

// Metal
guard let dev = MTLCreateSystemDefaultDevice() else { fail("no Metal device") }
print("Metal device: \(dev.name)")
let queue = dev.makeCommandQueue()!
for n in names {
    let text = try String(contentsOf: src.appendingPathComponent(n + ".metal"), encoding: .utf8)
    let lib: MTLLibrary
    do { lib = try dev.makeLibrary(source: text + metalKernel, options: nil) } catch { fail("MSL \(n): \(error)") }
    let pso = try dev.makeComputePipelineState(function: lib.makeFunction(name: "mew_golden")!)
    let td = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: W, height: H, mipmapped: false)
    td.usage = [.shaderWrite]; td.storageMode = .shared
    let tex = dev.makeTexture(descriptor: td)!
    let cb = queue.makeCommandBuffer()!, enc = cb.makeComputeCommandEncoder()!
    enc.setComputePipelineState(pso); enc.setTexture(tex, index: 0)
    enc.dispatchThreads(MTLSize(width: W, height: H, depth: 1), threadsPerThreadgroup: MTLSize(width: 8, height: 8, depth: 1))
    enc.endEncoding(); cb.commit(); cb.waitUntilCompleted()
    var px = [UInt8](repeating: 0, count: W * H * 4)
    tex.getBytes(&px, bytesPerRow: W * 4, from: MTLRegionMake2D(0, 0, W, H), mipmapLevel: 0)
    savePNG(px, out.appendingPathComponent(n + ".msl.png"))
}

// OpenGL 4.1 core, hardware only (no software fallback).
var attrs: [CGLPixelFormatAttribute] = [kCGLPFAOpenGLProfile, CGLPixelFormatAttribute(UInt32(kCGLOGLPVersion_GL4_Core.rawValue)),
                                        kCGLPFAAccelerated, kCGLPFANoRecovery, CGLPixelFormatAttribute(0)]
var pf: CGLPixelFormatObj?; var npf: GLint = 0
CGLChoosePixelFormat(&attrs, &pf, &npf)
guard let pixelFormat = pf else { fail("no accelerated GL pixel format") }
var ctx: CGLContextObj?
CGLCreateContext(pixelFormat, nil, &ctx); CGLSetCurrentContext(ctx)
print("GL renderer: \(String(cString: glGetString(GLenum(GL_RENDERER))))")
var fbo: GLuint = 0, rt: GLuint = 0, vao: GLuint = 0
glGenTextures(1, &rt); glBindTexture(GLenum(GL_TEXTURE_2D), rt)
glTexImage2D(GLenum(GL_TEXTURE_2D), 0, GL_RGBA8, GLsizei(W), GLsizei(H), 0, GLenum(GL_RGBA), GLenum(GL_UNSIGNED_BYTE), nil)
glGenFramebuffers(1, &fbo); glBindFramebuffer(GLenum(GL_FRAMEBUFFER), fbo)
glFramebufferTexture2D(GLenum(GL_FRAMEBUFFER), GLenum(GL_COLOR_ATTACHMENT0), GLenum(GL_TEXTURE_2D), rt, 0)
glGenVertexArrays(1, &vao); glBindVertexArray(vao)
glViewport(0, 0, GLsizei(W), GLsizei(H))

func compile(_ kind: Int32, _ text: String, _ what: String) -> GLuint {
    let s = glCreateShader(GLenum(kind))
    text.withCString { var p: UnsafePointer<GLchar>? = $0; glShaderSource(s, 1, &p, nil) }
    glCompileShader(s)
    var ok: GLint = 0; glGetShaderiv(s, GLenum(GL_COMPILE_STATUS), &ok)
    if ok != GL_TRUE { var log = [GLchar](repeating: 0, count: 4096); glGetShaderInfoLog(s, 4096, nil, &log); fail("\(what): \(String(cString: log))") }
    return s
}
let vs = compile(GL_VERTEX_SHADER, "#version 410\nvoid main() { vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)); gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }\n", "vertex")
let agslShim = "#version 410\n#define float2 vec2\n#define float3 vec3\n#define float4 vec4\n#define half4 vec4\n"
for n in names {
    for (ext, target) in [("glsl", "glsl"), ("agsl", "agsl")] {
        var text = try String(contentsOf: src.appendingPathComponent("\(n).\(ext)"), encoding: .utf8)
        text = ext == "glsl" ? text.replacingOccurrences(of: "#version 300 es\nprecision highp float;\n", with: "#version 410\n") : agslShim + text
        let fs = compile(GL_FRAGMENT_SHADER, text + glMain, "\(target) \(n)")
        let prog = glCreateProgram(); glAttachShader(prog, vs); glAttachShader(prog, fs); glLinkProgram(prog)
        glUseProgram(prog); glDrawArrays(GLenum(GL_TRIANGLES), 0, 3); glFinish()
        var px = [UInt8](repeating: 0, count: W * H * 4)
        // Row r of the readback is gl_FragCoord.y = r + 0.5, i.e. grid row j = r, as in the Metal texture.
        glReadPixels(0, 0, GLsizei(W), GLsizei(H), GLenum(GL_RGBA), GLenum(GL_UNSIGNED_BYTE), &px)
        savePNG(px, out.appendingPathComponent("\(n).\(target).png"))
        glDeleteProgram(prog); glDeleteShader(fs)
    }
}

// Compare with the Metal image.
var worst = 0
for n in names {
    let ref = loadPNG(out.appendingPathComponent(n + ".msl.png"))
    var line = n.padding(toLength: 18, withPad: " ", startingAt: 0)
    for t in ["agsl", "glsl", "godot"] {
        let img = loadPNG(out.appendingPathComponent("\(n).\(t).png"))
        var d = 0, count = 0
        for k in 0..<ref.count { let e = abs(Int(ref[k]) - Int(img[k])); d = max(d, e); if e > TOL { count += 1 } }
        worst = max(worst, d)
        line += "  \(t) max \(d)/255" + (count > 0 ? " (\(count) ch > \(TOL))" : "")
    }
    print(line)
}
print("worst \(worst)/255, tolerance \(TOL)/255")
exit(worst > TOL ? 1 : 0)
