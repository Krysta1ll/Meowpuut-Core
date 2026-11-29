#!/usr/bin/env swift
// Benchmark macOS Apple System Pinyin IME (SCIM.ITABC for Simplified, TCIM.Pinyin for Traditional)
// on Meowpuut-Core's Tests/eval/*.tsv sentence benchmarks using exact eval-ranking.py metrics.
//
// Usage:
//   .build/eval-apple-ime <eval.tsv> [--dump out.tsv] [--limit N]
import AppKit
import Carbon
import Foundation

struct Row { let script: String; let target: String; let pinyin: String }
struct Stat { var n = 0; var exact = 0; var oneEdit = 0; var charSum = 0.0; var picks = 0; var onePick = 0 }

let args = Array(CommandLine.arguments.dropFirst())
guard let filePath = args.first else {
    fputs("Usage: eval-apple-ime <eval.tsv> [--dump out.tsv] [--limit N]\n", stderr)
    exit(2)
}
var dumpPath: String? = nil
var limit: Int? = nil
var ai = 1
while ai < args.count {
    if args[ai] == "--dump", ai + 1 < args.count { dumpPath = args[ai + 1]; ai += 2 }
    else if args[ai] == "--limit", ai + 1 < args.count { limit = Int(args[ai + 1]); ai += 2 }
    else { ai += 1 }
}

var rows: [Row] = []
let raw = try String(contentsOfFile: filePath, encoding: .utf8)
for line in raw.split(separator: "\n", omittingEmptySubsequences: true) {
    if line.hasPrefix("#") { continue }
    let cols = line.split(separator: "\t", omittingEmptySubsequences: false)
    guard cols.count >= 3 else { continue }
    let sc = String(cols[0]).trimmingCharacters(in: .whitespaces)
    guard sc == "t" || sc == "s" else { continue }
    let tgt = String(cols[1]).trimmingCharacters(in: .whitespaces)
    let py = cols[2].split(whereSeparator: { $0.isWhitespace }).joined()
    rows.append(Row(script: sc, target: tgt, pinyin: py))
}
if let lim = limit {
    let half = max(1, lim / 2)
    let tRows = rows.filter { $0.script == "t" }.prefix(half)
    let sRows = rows.filter { $0.script == "s" }.prefix(lim - tRows.count)
    rows = Array(tRows) + Array(sRows)
}

func editDistance(_ a: String, _ b: String) -> Int {
    let sa = Array(a), sb = Array(b)
    var prev = Array(0...sb.count)
    for (i, x) in sa.enumerated() {
        var cur = [i + 1]
        for (j, y) in sb.enumerated() {
            cur.append(min(prev[j + 1] + 1, cur[j] + 1, prev[j] + (x == y ? 0 : 1)))
        }
        prev = cur
    }
    return prev.last ?? 0
}

func findSource(_ id: String) -> TISInputSource? {
    let filter = [kTISPropertyInputSourceID as String: id] as CFDictionary
    return (TISCreateInputSourceList(filter, true)?.takeRetainedValue() as? [TISInputSource])?.first
}
func isEnabled(_ src: TISInputSource) -> Bool {
    guard let p = TISGetInputSourceProperty(src, kTISPropertyInputSourceIsEnabled) else { return false }
    return CFBooleanGetValue(Unmanaged<CFBoolean>.fromOpaque(p).takeUnretainedValue())
}

let savedSource = TISCopyCurrentKeyboardInputSource().takeRetainedValue()
let toManage = [
    "com.apple.inputmethod.SCIM", "com.apple.inputmethod.SCIM.ITABC",
    "com.apple.inputmethod.TCIM", "com.apple.inputmethod.TCIM.Pinyin",
].compactMap { id -> (String, TISInputSource, Bool)? in
    guard let s = findSource(id) else { return nil }
    return (id, s, isEnabled(s))
}
for (_, s, wasOn) in toManage where !wasOn { _ = TISEnableInputSource(s) }
defer {
    TISSelectInputSource(savedSource)
    for (_, s, wasOn) in toManage.reversed() where !wasOn { _ = TISDisableInputSource(s) }
}
guard let scim = findSource("com.apple.inputmethod.SCIM.ITABC"),
      let tcim = findSource("com.apple.inputmethod.TCIM.Pinyin") else {
    fputs("ERROR: SCIM.ITABC or TCIM.Pinyin not found\n", stderr)
    exit(1)
}

let vkMap: [Character: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9,
    "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "o": 31, "u": 32,
    "i": 34, "p": 35, "l": 37, "j": 38, "k": 40, "n": 45, "m": 46, " ": 49, "\r": 36,
    "'": 39, "\u{1b}": 53
]

let app = NSApplication.shared
app.setActivationPolicy(.regular)
app.finishLaunching()
let win = NSWindow(contentRect: NSRect(x: 100, y: 100, width: 420, height: 120),
                   styleMask: [.titled], backing: .buffered, defer: false)
win.title = "Meowpuut Apple IME Eval"
let tv = NSTextView(frame: NSRect(x: 0, y: 0, width: 420, height: 120))
win.contentView = tv
win.makeKeyAndOrderFront(nil)
win.makeFirstResponder(tv)
app.activate(ignoringOtherApps: true)

func pump(_ sec: Double) {
    let until = Date().addingTimeInterval(sec)
    while Date() < until {
        if let ev = app.nextEvent(matching: .any, until: until, inMode: .default, dequeue: true) {
            app.sendEvent(ev)
        }
    }
}
func sendKey(_ ch: Character) {
    guard let kc = vkMap[ch],
          let cge = CGEvent(keyboardEventSource: nil, virtualKey: kc, keyDown: true),
          let ev = NSEvent(cgEvent: cge) else { return }
    _ = tv.inputContext?.handleEvent(ev)
}
pump(0.35)

var currentScript = ""
func ensureScript(_ sc: String) {
    if sc == currentScript { return }
    _ = TISSelectInputSource(sc == "t" ? tcim : scim)
    pump(0.45)
    currentScript = sc
}

func convertSentence(_ row: Row) -> (String, Int) {
    ensureScript(row.script)
    if tv.hasMarkedText() { sendKey("\u{1b}"); pump(0.03) }
    tv.string = ""
    for ch in row.pinyin.lowercased() {
        sendKey(ch)
        pump(0.01)
    }
    pump(0.03)
    var picks = 0
    while tv.hasMarkedText() && picks < 20 {
        let before = tv.string
        sendKey(" ")
        picks += 1
        pump(0.05)
        if tv.hasMarkedText() && tv.string == before {
            sendKey("\r")
            pump(0.03)
            break
        }
    }
    let out = tv.string.replacingOccurrences(of: " ", with: "").trimmingCharacters(in: .whitespacesAndNewlines)
    if tv.hasMarkedText() { sendKey("\u{1b}"); pump(0.02) }
    return (out, max(1, picks))
}

var byScript: [String: Stat] = ["t": Stat(), "s": Stat()]
var dumpLines: [String] = ["script\tok\tedits\tpicks\ttarget\tproduced\tpinyin"]
let ordered = rows.filter { $0.script == "s" } + rows.filter { $0.script == "t" }
for (idx, row) in ordered.enumerated() {
    let (prod, picks) = convertSentence(row)
    let ed = editDistance(prod, row.target)
    let ok = (prod == row.target)
    var st = byScript[row.script]!
    st.n += 1
    if ok { st.exact += 1 }
    if !ok && ed == 1 { st.oneEdit += 1 }
    st.charSum += max(0.0, 1.0 - Double(ed) / Double(max(1, row.target.count)))
    st.picks += picks
    if picks == 1 { st.onePick += 1 }
    byScript[row.script] = st
    dumpLines.append("\(row.script)\t\(ok ? 1 : 0)\t\(ed)\t\(picks)\t\(row.target)\t\(prod)\t\(row.pinyin)")
    if (idx + 1) % 100 == 0 {
        fputs("  progress: \(idx + 1)/\(ordered.count)\n", stderr)
    }
}

func fmt(_ label: String, _ st: Stat) {
    guard st.n > 0 else { return }
    let sPct = Double(st.exact) * 100.0 / Double(st.n)
    let cPct = st.charSum * 100.0 / Double(st.n)
    let pMean = Double(st.picks) / Double(st.n)
    let p1 = Double(st.onePick) * 100.0 / Double(st.n)
    let fail = st.n - st.exact
    print(String(format: "%-6s %5d %8.1f%% %7.1f%% %7.2f %7.1f%% %5d %7d",
                 (label as NSString).utf8String!, st.n, sPct, cPct, pMean, p1, fail, st.oneEdit))
}

var all = Stat()
for st in byScript.values {
    all.n += st.n; all.exact += st.exact; all.oneEdit += st.oneEdit
    all.charSum += st.charSum; all.picks += st.picks; all.onePick += st.onePick
}
print("\(filePath): \(all.n) sentences (Apple macOS System Pinyin: TCIM.Pinyin / SCIM.ITABC)")
print("script     n  sentence    char   picks   1-pick  fail  1-edit")
fmt("t", byScript["t"]!)
fmt("s", byScript["s"]!)
fmt("all", all)

if let dp = dumpPath {
    try dumpLines.joined(separator: "\n").appending("\n").write(toFile: dp, atomically: true, encoding: .utf8)
}
