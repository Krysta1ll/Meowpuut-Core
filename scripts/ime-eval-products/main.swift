import Foundation
// main.swift IN OUT on|off: the product's own list for each item
let a = CommandLine.arguments
let lines = try! String(contentsOfFile: a[1], encoding: .utf8).split(separator: "\n").map { $0.split(separator: "\t", omittingEmptySubsequences: false).map(String.init) }
let mix = a[3] == "on"
var backends: [String: ChineseWithJapaneseBackend] = [:]
var out = ""
for r in lines {
    let key = r[1] + r[2]
    if backends[key] == nil {
        let b = try! ChineseWithJapaneseBackend(mode: r[2] == "zhuyin" ? .zhuyin : .pinyin, emojiCell: false, mixJapanese: mix)
        b.setSimplified(r[1] == "s"); backends[key] = b
    }
    let b = backends[key]!
    b.clear()
    for u in r[4].unicodeScalars { _ = b.key(Int32(u.value), modifiers: 0) }
    let c = b.candidates(limit: 256).map(\.text)
    let rank = (c.firstIndex(of: r[3]) ?? -1) + 1
    out += "\(r[0])\t\(rank)\t\(c.first ?? "")\n"
}
try! out.write(toFile: a[2], atomically: true, encoding: .utf8)
