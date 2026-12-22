// Writes the iOS keyboard's own key and bar geometry as the layout fixtures
// `crates/meowpuut-kdl/tests/fixtures/layout/ios/<case>.json` (plan C3/C3f: Core's layout solve is checked against
// them to 0.01 pt). The numbers come from the app's KeyboardGeometry.swift, KeyboardKeys.swift and
// CandidateStripLayout.swift compiled as they are; this file only composes them the way
// KeyboardViewController.relayout does on that branch.
// Usage: geomdump <out-dir> <host-commit>
import CoreGraphics
import Foundation

let hostRef = "release/next-ios-2"
let vc = "iOS/Keyboard/KeyboardViewController.swift"

struct Fail: Error, CustomStringConvertible { let description: String }

func num(_ v: CGFloat) -> String {
    precondition(v.isFinite, "non-finite value in fixture")
    return String(describing: Double(v))
}
func str(_ s: String) -> String {
    var out = "\""
    for u in s.unicodeScalars {
        switch u {
        case "\"": out += "\\\""
        case "\\": out += "\\\\"
        default:
            if u.value < 0x20 { out += String(format: "\\u%04x", u.value) } else { out.unicodeScalars.append(u) }
        }
    }
    return out + "\""
}
func rect(_ r: CGRect, dx: CGFloat = 0, dy: CGFloat = 0) -> String {
    "[\(num(r.minX + dx)), \(num(r.minY + dy)), \(num(r.width)), \(num(r.height))]"
}
func list(_ items: [String]) -> String { "[" + items.joined(separator: ", ") + "]" }

// MLI1 slot fields (docs/mew/LAYOUT.md §3.1).
func role(_ k: KeyboardKey) -> Int {
    if k.action == .space { return 3 }
    switch k.style { case .accent: return 2; case .utility: return 1; case .character: return k.action == .shift ? 1 : 0 }
}

func klass(_ k: KeyboardKey) -> Int {
    switch k.action {
    case .space: return 1
    case .returnKey: return 2
    case .delete: return 3
    case .shift: return 4
    case .toggleEnglish, .globe: return 5
    case .page, .zhuyinPage: return 6
    case .emoji, .kaomoji: return 7
    case .text: return k.style == .utility ? 8 : 0
    default: return 0
    }
}

/// bit0 required is not a host concept (README); bit1 enabled; bit2 has_menu (the language key's switch strip).
func flags(_ k: KeyboardKey) -> Int { (k.enabled ? 2 : 0) | (k.hasMenu ? 4 : 0) }

func align(_ a: KeyRowAlignment) -> String {
    switch a { case .centered: "centered"; case .justified: "justified"; case .splitEdges: "splitEdges" }
}

/// The code the layout harness reads for a slot's row alignment (0 is "auto", which the hosts never use).
func alignCode(_ a: KeyRowAlignment) -> Int {
    switch a { case .centered: 1; case .justified: 2; case .splitEdges: 3 }
}

func idiomName(_ i: KeyboardIdiom) -> String {
    switch i { case .phone: "phone"; case .phoneLandscape: "landscape"; case .widePhone: "wide"; case .pad: "pad" }
}

func idiomCode(_ i: KeyboardIdiom) -> Int {
    switch i { case .phone: 0; case .phoneLandscape: 1; case .widePhone: 2; case .pad: 3 }
}

func context(_ mode: InputMode, english: Bool = false, page: Int = 0, pad: Bool = false, globe: Bool = false,
             dynamic: ZhuyinDynamic.Keys? = nil) -> KeyboardKeyContext {
    var c = KeyboardKeyContext(mode: mode, english: english, page: page, shift: .off, simplified: false, needsGlobe: globe,
                               spaceTitle: "空格", returnTitle: "換行", returnAccent: true, returnEnabled: true)
    c.pad = pad
    c.zhuyinDynamic = dynamic
    return c
}

// The collapsed strip's sample: a sentence past the 70 % limit, short words and one Japanese reading. Widths are measured
// as CandidateStripLayoutTests.swift:15-17 measures them (20 pt a full-width character, 11 pt a Latin one), with its
// 9 pt paw (:21): the device's own font and SF Symbol widths are not pure (README).
let cellTexts = ["今天晚上我們一起去吃寿司吧然後看電影", "你好", "妳好", "你", "すし", "尼", "泥", "擬", "逆"]
let cellJapanese: Set<Int> = [4]
let cellPaw: CGFloat = 9
func measure(_ text: String) -> CGFloat { text.unicodeScalars.reduce(0) { $0 + ($1.value < 0x2E80 ? 11 : 20) } }

func check(_ ok: Bool, _ what: String) throws { if !ok { throw Fail(description: "cross-check failed: \(what)") } }

/// The host's own unit-test assertions re-checked here (file:line on hostRef).
func crossChecks() throws {
    let phone = CandidateRegionLayout(width: 393, idiom: .phone)
    try check(phone.scale == 1 && phone.height == 80, "KeyboardGeometryTests.swift:387 phone bar 80")
    try check(phone.glass.minX == 4 && phone.glass.maxX == 389, "KeyboardGeometryTests.swift:389 glass 4…389")
    let landscape = CandidateRegionLayout(width: 800, idiom: .phoneLandscape)
    try check(landscape.height == 62 && landscape.glass.height == 36, "KeyboardGeometryTests.swift:398 landscape bar")
    let pad = CandidateRegionLayout(width: 820, idiom: .pad)
    try check(pad.height == 92 && pad.glass.height == 53 && pad.fontSize == 21, "KeyboardGeometryTests.swift:400 iPad bar")
    let keys = KeyMetrics(idiom: .phone, width: 393, rows: 4)
    try check(keys.sideMargin == 3 && keys.keyGap == 6 && keys.keyHeight == 42 && keys.rowGap == 11 && keys.topPadding == 6,
              "KeyboardGeometryTests.swift:402 phone key metrics")
    let zhuyin = KeyMetrics(idiom: .phone, width: 393, rows: 5)
    try check(zhuyin.keyHeight == 37 && zhuyin.rowGap == 7.5 && zhuyin.topPadding == 4, "KeyboardGeometryTests.swift:405 Zhuyin metrics")
    let long = "今天晚上我們一起去吃寿司吧然後看電影"
    let cells = CandidateStripLayout.cells(texts: [long, "今天", "今"], japanese: [], available: 260, maximum: 182, paw: 9, measure: measure)
    try check(cells[0].width == 182 && cells[0].shortened && cells[1].width == 59 && cells[2].width == 39,
              "CandidateStripLayoutTests.swift:101-103 cell widths")
}

let crossCheckNotes = [
    "iOS/tests/KeyboardGeometryTests.swift:387-405 (393 pt bar 80 pt, glass 4…389; landscape bar 62; iPad bar 92; key metrics 4 and 5 rows)",
    "iOS/tests/CandidateStripLayoutTests.swift:101-103 (a long candidate is 70 % of the row; 你好-sized words 59 pt, one character 39 pt)",
    "iOS/tests/KeyboardGeometryTests.swift (hit frames tile each row and meet between rows; re-checked on every case)",
]

struct PageCase { let name: String; let make: (Bool) -> KeyboardKeyContext; let pageId: Int }

let pages: [PageCase] = [
    PageCase(name: "pinyin", make: { context(.pinyin, pad: $0) }, pageId: 0x0000),
    PageCase(name: "english", make: { context(.pinyin, english: true, pad: $0) }, pageId: 0x0000),
    PageCase(name: "pinyin-globe", make: { context(.pinyin, pad: $0, globe: true) }, pageId: 0x0000),
    PageCase(name: "zhuyin", make: { context(.zhuyin, pad: $0) }, pageId: 0x0001),
    PageCase(name: "zhuyin-english", make: { context(.zhuyin, english: true, pad: $0) }, pageId: 0x0000),
    PageCase(name: "zhuyin-symbols1", make: { context(.zhuyin, page: 1, pad: $0) }, pageId: 0x0010),
    PageCase(name: "zhuyin-symbols2", make: { context(.zhuyin, page: 2, pad: $0) }, pageId: 0x0011),
    PageCase(name: "zhuyin-initials", make: { context(.zhuyin, pad: $0, dynamic: ZhuyinDynamic.Keys(page: .initials, open: ["ㄅ"])) }, pageId: 0x0002),
    PageCase(name: "zhuyin-finals", make: { context(.zhuyin, pad: $0, dynamic: ZhuyinDynamic.Keys(page: .finals, open: ["ㄚ"])) }, pageId: 0x0003),
    PageCase(name: "pinyin-symbols1", make: { context(.pinyin, page: 1, pad: $0) }, pageId: 0x0010),
    PageCase(name: "english-symbols2", make: { context(.pinyin, english: true, page: 2, pad: $0) }, pageId: 0x0011),
    PageCase(name: "japanese-symbols1", make: { context(.japanese, page: 1, pad: $0) }, pageId: 0x0010),
    PageCase(name: "ninekey", make: { context(.nineKey, pad: $0) }, pageId: 0x0004),
    PageCase(name: "ninekey-numbers", make: { context(.nineKey, page: NineKeyLayout.numberPage, pad: $0) }, pageId: 0x0005),
]
let sizes: [(KeyboardIdiom, CGFloat)] = [
    (.phone, 320), (.phone, 375), (.phone, 393), (.phone, 402), (.phone, 440),
    (.phoneLandscape, 667), (.phoneLandscape, 852), (.phoneLandscape, 932),
    (.widePhone, 600), (.widePhone, 900), (.pad, 744), (.pad, 820), (.pad, 1032), (.pad, 1376),
]

func fixture(_ name: String, _ page: PageCase, idiom: KeyboardIdiom, width: CGFloat, cats: Bool, commit: String) throws -> String {
    // The cloud's rim where cats are shown, the capsule's 0 where not; the edge-hugging classic seating only at 393 pt.
    let rim: CGFloat = cats ? 0.16 : 0
    let shape: GlassShape = cats ? .cloud : .capsule
    let edge = cats && width == 393
    let ctx = page.make(idiom == .pad)
    let set = KeyboardKeyBuilder.build(ctx)
    // relayout, safe-area insets 0, no wide-deck style (the split and merged decks are not covered: README).
    let keyWidth = set.layoutWidth(idiom.keyDeckWidth(available: width))
    let region = CandidateRegionLayout(width: width, idiom: idiom, cats: cats, rim: rim,
                                       edgeAssets: edge ? ("mimimo_edge_rest", "momo_edge_rest") : nil)
    let baseRows = KeyMetrics.baseRows(mode: ctx.mode)
    let base = KeyMetrics(idiom: idiom, width: width, rows: baseRows, cats: region.cats)
    let area = base.areaHeight(rows: baseRows)
    var metrics = KeyMetrics(idiom: idiom, width: width, rows: set.rowCount, cats: region.cats)
    metrics.keyHeight = max(1, (area - metrics.topPadding - metrics.bottomPadding
                                - CGFloat(set.rowCount - 1) * metrics.rowGap) / CGFloat(set.rowCount)).rounded(.down)
    metrics.bottomPadding += max(0, area - metrics.areaHeight(rows: set.rowCount))
    let placed = set.placements(width: keyWidth, metrics: metrics)
    let deckX = (width - keyWidth) / 2
    let deckY = region.height

    var expectedTop: CGFloat = 0
    for (r, row) in placed.enumerated() {
        try check(row.first!.hitFrame.minX == 0 && row.last!.hitFrame.maxX == keyWidth, "\(name) row \(r) spans the keys")
        for i in 1..<row.count { try check(row[i - 1].hitFrame.maxX == row[i].hitFrame.minX, "\(name) row \(r) seam \(i)") }
        try check(row.first!.hitFrame.minY == expectedTop, "\(name) row \(r) meets the row above")
        expectedTop = row.first!.hitFrame.maxY
    }
    try check(abs(expectedTop - metrics.areaHeight(rows: set.rowCount)) < 0.01, "\(name) hit frames end at the area's bottom")

    // 字景's rows: the input mode's base grid, from the keyboard's top (KeyboardViewController.swift:1532-1543).
    var baseLayout = metrics
    if set.rowCount != baseRows {
        baseLayout = base
        baseLayout.keyHeight = max(1, (area - baseLayout.topPadding - baseLayout.bottomPadding
                                       - CGFloat(baseRows - 1) * baseLayout.rowGap) / CGFloat(baseRows)).rounded(.down)
    }
    let rowCenters = (0..<baseRows).map { deckY + baseLayout.topPadding + CGFloat($0) * (baseLayout.keyHeight + baseLayout.rowGap) + baseLayout.keyHeight / 2 }

    // The collapsed strip: cells left to right from 2 pt, 4 pt apart (CandidateStripUIView.swift:277-281), in a strip as wide
    // as the row and as tall as the glass's content band (CandidateRegionView.swift:310, :338-341). Coordinates are MLC1's:
    // the origin is the top-left of the bar, which is the glass frame (MLY1.bar).
    let band = GlassEdge.band(shape, height: region.glass.height)
    let stripY = band.top
    let cells = CandidateStripLayout.cells(texts: cellTexts, japanese: cellJapanese, available: region.candidateRoom,
                                           maximum: region.maximumCandidateWidth, paw: cellPaw, measure: measure)
    var x: CGFloat = 2
    var cellJson: [String] = []
    for cell in cells {
        cellJson.append("      {\"index\": \(cell.index), \"japanese\": \(cell.japanese), \"shortened\": \(cell.shortened), "
                        + "\"rect\": \(rect(CGRect(x: region.row.minX - region.glass.minX + x, y: stripY, width: cell.width, height: band.bottom - band.top)))}")
        x += cell.width + CandidateStripLayout.spacing
    }

    var j = "{\n  \"schema\": \"meowpuut-layout-fixture/1\",\n  \"case\": \(str(name)),\n  \"platform\": \"ios\",\n"
    j += "  \"tolerance_pt\": 0.01,\n"
    j += "  \"input\": {\n"
    j += "    \"platform\": \"ios\",\n"
    j += "    \"idiom\": \(str(idiomName(idiom))), \"idiom_code\": \(idiomCode(idiom)),\n"
    j += "    \"orientation\": \(str(idiom == .phoneLandscape ? "landscape" : idiom == .phone ? "portrait" : "any")),\n"
    j += "    \"view_w\": \(num(width)), \"view_h\": \(num((region.height + area).rounded())),\n"
    j += "    \"safe_area\": [0.0, 0.0, 0.0, 0.0],\n"
    j += "    \"ime\": \(str(ctx.mode.rawValue)), \"english\": \(ctx.english), \"page\": \(ctx.page), \"page_id\": \(page.pageId),\n"
    j += "    \"form\": \(str(page.pageId == 0x0004 ? "nineKey" : "ime")), \"floating\": false, \"handwriting\": false,\n"
    j += "    \"pad\": \(ctx.pad), \"needs_globe\": \(ctx.needsGlobe), \"deck_plan\": null,\n"
    j += "    \"cats\": \(cats), \"rim\": \(num(rim)), \"edge_seating\": \(edge),\n"
    j += "    \"height_offset\": 0.0, \"text_size\": \"standard\",\n"
    j += "    \"rows\": \(set.rowCount), \"base_rows\": \(baseRows), \"reference_columns\": \(set.referenceColumns), \"keys_width\": \(num(keyWidth)),\n"
    var slots: [String] = []
    for (r, row) in set.rows.enumerated() {
        for (c, key) in row.enumerated() {
            slots.append("      {\"row\": \(r), \"col\": \(c), \"role\": \(role(key)), \"class\": \(klass(key)), \"flags\": \(flags(key)), "
                         + "\"units\": \(num(set.specs[r].units[c])), \"align\": \(alignCode(set.specs[r].alignment))}")
        }
    }
    j += "    \"slots\": [\n" + slots.joined(separator: ",\n") + "\n    ],\n"
    j += "    \"candidate_texts\": \(list(cellTexts.map(str))), \"candidate_japanese\": \(list(cellJapanese.sorted().map(String.init))),\n"
    j += "    \"candidate_measure\": \"cjk 20 pt, latin 11 pt per scalar\", \"candidate_paw\": \(num(cellPaw))\n"
    j += "  },\n"
    j += "  \"expect\": {\n"
    // `bar` is the glass frame, as MLY1.bar; the whole candidate region is `region1`.
    j += "    \"bar\": \(rect(region.glass)),\n"
    j += "    \"region1\": [0.0, 0.0, \(num(width)), \(num(region.height))],\n"
    j += "    \"deck\": [\(num(deckX)), \(num(deckY)), \(num(keyWidth)), \(num(area))],\n"
    j += "    \"metrics\": {\"side_margin\": \(num(metrics.sideMargin)), \"key_gap\": \(num(metrics.keyGap)), \"key_height\": \(num(metrics.keyHeight)), "
    j += "\"row_gap\": \(num(metrics.rowGap)), \"top_padding\": \(num(metrics.topPadding)), \"bottom_padding\": \(num(metrics.bottomPadding)), "
    j += "\"area_height\": \(num(metrics.areaHeight(rows: set.rowCount))), \"corner_radius\": \(num(metrics.cornerRadius))},\n"
    j += "    \"rows\": [\n"
    j += set.specs.enumerated().map { r, spec in
        "      {\"row\": \(r), \"align\": \(str(align(spec.alignment))), \"refcols\": \(set.referenceColumns), \"units\": \(list(spec.units.map(num))), \"edge_gap\": \(num(spec.edgeGap))}"
    }.joined(separator: ",\n")
    j += "\n    ],\n"
    j += "    \"keys\": [\n"
    var keys: [String] = []
    for (r, row) in placed.enumerated() {
        for p in row {
            let key = set.rows[r][p.column]
            keys.append("      {\"id\": \"r\(r)c\(p.column)\", \"row\": \(r), \"col\": \(p.column), \"role\": \(role(key)), \"class\": \(klass(key)), "
                        + "\"flags\": \(flags(key)), \"units\": \(num(set.specs[r].units[p.column])), \"label\": \(str(key.label)), "
                        + "\"rect\": \(rect(p.frame, dx: deckX, dy: deckY)), \"hit\": \(rect(p.hitFrame, dx: deckX, dy: deckY))}")
        }
    }
    j += keys.joined(separator: ",\n")
    j += "\n    ],\n"
    j += "    \"row_centers\": \(list(rowCenters.map(num))),\n"
    j += "    \"glass\": \(rect(region.glass)),\n"
    // Cats seated on the bar (placeCats / reservingCatSpace) move the row and the expand key by the day's seating: not
    // reproducible here, so the fields a harness compares are null and the unseated values keep a different name.
    let seatingPending = cats && !edge
    let cellsJson = "[\n" + cellJson.joined(separator: ",\n") + "\n    ]"
    if seatingPending {
        j += "    \"candidate_row\": null,\n    \"chevron\": null,\n    \"max_candidate_width\": null, \"candidate_room\": null,\n"
    } else {
        j += "    \"candidate_row\": \(rect(region.row)),\n"
        j += "    \"chevron\": \(rect(region.chevron)),\n"
        j += "    \"max_candidate_width\": \(num(region.maximumCandidateWidth)), \"candidate_room\": \(num(region.candidateRoom)),\n"
    }
    j += "    \"pill_height\": \(num(region.pillHeight)), \"font_size\": \(num(region.fontSize)), \"status_font_size\": \(num(region.statusFontSize)), \"bar_scale\": \(num(region.scale)),\n"
    j += "    \"cat_seating_pending\": \(seatingPending),\n"
    if seatingPending {
        j += "    \"before_cat_seating\": {\"candidate_row\": \(rect(region.row)), \"chevron\": \(rect(region.chevron)), "
        j += "\"max_candidate_width\": \(num(region.maximumCandidateWidth)), \"candidate_room\": \(num(region.candidateRoom)), \"candidate_cells\": \(cellsJson)},\n"
    } else {
        j += "    \"before_cat_seating\": null,\n"
    }
    if edge {
        j += "    \"edge_cats\": {\"mimimo\": \(rect(region.edgeCats[0].frame)), \"momo\": \(rect(region.edgeCats[1].frame)), \"tail\": \(rect(region.edgeTail))},\n"
    } else {
        j += "    \"edge_cats\": null,\n"
    }
    j += "    \"candidate_cells\": " + (seatingPending ? "null" : cellsJson) + "\n"
    j += "  },\n"
    j += "  \"source\": {\n"
    j += "    \"generator\": \"crates/meowpuut-kdl/tests/fixtures/layout/gen/ios/main.swift\",\n"
    j += "    \"host_repo\": \"Meowpuut-iOS\", \"host_ref\": \(str(hostRef)), \"host_commit\": \(str(commit)),\n"
    j += "    \"compiled\": [\"iOS/Keyboard/KeyboardGeometry.swift\", \"iOS/Keyboard/KeyboardKeys.swift\", \"iOS/Keyboard/CandidateStripLayout.swift\", "
    j += "\"iOS/Keyboard/ZhuyinDynamic.swift\", \"iOS/Keyboard/ZhuyinPinyinHints.swift\", \"Sources/CatSprites.swift\", \"Sources/CatSpriteData.swift\", "
    j += "\"Sources/Appearance.swift\", \"iOS/SharedKeyboardSettings.swift\", \"iOS/InterfaceText.swift\", \"iOS/tests/Support/InputMode.swift\"],\n"
    j += "    \"composition\": [\"\(vc):1404-1405 keyWidth/keysFrame\", \"\(vc):1431-1440 region, base rows, area\", "
    j += "\"\(vc):1472-1478 keyHeight floor and bottomPadding\", \"\(vc):1527 keys areaTop = region.height\", \"\(vc):1532-1543 base row centres\", "
    j += "\"iOS/Keyboard/CandidateRegionView.swift:685 strip cells\", \"iOS/Keyboard/CandidateStripUIView.swift:277-281 cell x\"],\n"
    j += "    \"cross_checks\": \(list(crossCheckNotes.map(str)))\n"
    j += "  }\n}\n"
    return j
}

let args = CommandLine.arguments
guard args.count == 3 else { FileHandle.standardError.write("usage: geomdump <out-dir> <host-commit>\n".data(using: .utf8)!); exit(2) }
let outDir = URL(fileURLWithPath: args[1], isDirectory: true)
do {
    try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
    try crossChecks()
    var written = 0
    for page in pages {
        for (idiom, width) in sizes {
            for cats in [true, false] {
                if !cats && ![393, 852, 820].contains(width) { continue }
                let name = "\(page.name)-\(idiomName(idiom))-\(Int(width))-\(cats ? "cats" : "plain")"
                let text = try fixture(name, page, idiom: idiom, width: width, cats: cats, commit: args[2])
                try text.write(to: outDir.appendingPathComponent("\(name).json"), atomically: true, encoding: .utf8)
                written += 1
            }
        }
    }
    print("ios: \(written) cases")
} catch {
    FileHandle.standardError.write("FAIL: \(error)\n".data(using: .utf8)!)
    exit(1)
}
