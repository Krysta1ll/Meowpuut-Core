// Writes the Android keyboard's own key and bar geometry as the layout fixtures
// `crates/meowpuut-kdl/tests/fixtures/layout/android/<case>.json` (plan C3/C3f: Core's layout solve is checked
// against them to 0.01 dp). The numbers come from the app's Geometry.kt and Keys.kt compiled as they are; this file
// only composes them the way KeyboardView.onMeasure / onLayout / metrics() / glyphLayout() do on that branch.
// Usage: DumpKt <out-dir> <host-commit>
package com.krysta1ll.meowpuut.android.ime

import com.krysta1ll.meowpuut.android.engine.InputMode
import java.io.File

private const val HOST_REF = "release/next-android-2"
private const val IME = "Android/app/src/main/java/com/krysta1ll/meowpuut/android/ime"

private class Json {
    private val sb = StringBuilder()
    fun raw(s: String) = apply { sb.append(s) }
    override fun toString() = sb.toString()
}

private fun num(v: Float): String {
    check(v.isFinite()) { "non-finite value in fixture: $v" }
    return v.toString()
}
private fun num(v: Double): String = num(v.toFloat())
private fun str(s: String): String {
    val out = StringBuilder("\"")
    for (ch in s) when {
        ch == '"' -> out.append("\\\"")
        ch == '\\' -> out.append("\\\\")
        ch < ' ' -> out.append(String.format("\\u%04x", ch.code))
        else -> out.append(ch)
    }
    return out.append('"').toString()
}
private fun rect(b: Box, dx: Float = 0f, dy: Float = 0f) = "[${num(b.left + dx)}, ${num(b.top + dy)}, ${num(b.width)}, ${num(b.height)}]"
private fun list(items: List<String>) = items.joinToString(", ", "[", "]")

// MLI1 slot fields (docs/mew/LAYOUT.md §3.1).
private fun role(k: Key) = when {
    k.action == KeyAction.Space -> 3
    k.style == KeyStyle.ACCENT -> 2
    k.style == KeyStyle.UTILITY -> 1
    k.action == KeyAction.Shift -> 1
    else -> 0
}

private fun klass(k: Key) = when (k.action) {
    KeyAction.Space -> 1
    KeyAction.Return -> 2
    KeyAction.Delete -> 3
    KeyAction.Shift -> 4
    KeyAction.ToggleEnglish -> 5
    is KeyAction.Page, KeyAction.ZhuyinPage -> 6
    KeyAction.Emoji -> 7
    else -> if (k.style == KeyStyle.UTILITY && k.action is KeyAction.Text) 8 else 0
}

// bit0 required is not a host concept (README); bit1 enabled; bit2 has_menu (the language key's strip).
private fun flags(k: Key) = (if (k.enabled) 2 else 0) or (if (k.holdsStrip) 4 else 0)

private fun align(a: RowAlignment) = when (a) {
    RowAlignment.CENTERED -> "centered"
    RowAlignment.JUSTIFIED -> "justified"
    RowAlignment.SPLIT_EDGES -> "splitEdges"
}

// The code the layout harness reads for a slot's row alignment (0 is "auto", which the hosts never use).
private fun alignCode(a: RowAlignment) = when (a) {
    RowAlignment.CENTERED -> 1
    RowAlignment.JUSTIFIED -> 2
    RowAlignment.SPLIT_EDGES -> 3
}

private fun idiomName(i: Idiom) = when (i) {
    Idiom.PHONE -> "phone"
    Idiom.PHONE_LANDSCAPE -> "landscape"
    Idiom.WIDE_PHONE -> "wide"
    Idiom.TABLET -> "pad"
}

private fun idiomCode(i: Idiom) = when (i) {
    Idiom.PHONE -> 0
    Idiom.PHONE_LANDSCAPE -> 1
    Idiom.WIDE_PHONE -> 2
    Idiom.TABLET -> 3
}

private fun ctx(mode: InputMode, english: Boolean = false, page: Int = 0, expanded: Boolean = false,
                dynamic: ZhuyinDynamic.Keys? = null) =
    KeyContext(mode, english, page, ShiftState.OFF, false, false, "空格", "換行", true, true,
        expanded = expanded, emoji = false, zhuyinDynamic = dynamic)

private class PageCase(val name: String, val context: KeyContext, val pageId: Int)

private class Fail(msg: String) : IllegalStateException(msg)

private fun near(a: Float, b: Float, what: String) {
    if (kotlin.math.abs(a - b) > 0.01f) throw Fail("cross-check failed: $what: $a != $b")
}

/** The host's own unit-test assertions this generator re-checks on its output (file:line on HOST_REF). */
private fun crossChecks() {
    val set = KeyBuilder.build(ctx(InputMode.PINYIN))
    val m = KeyMetrics.fitted(Idiom.PHONE, 393f, 4, 4)
    val rows = KeyGrid.place(set.specs, 393f, set.referenceColumns, m)
    near(rows[0][0].frame.left, 3f, "GeometryTest.kt:154 q.left")
    near(rows[0][0].frame.width, (393f - 6 - 9 * 6) / 10, "GeometryTest.kt:155 q.width")
    near(rows[2].first().frame.left, 3f, "GeometryTest.kt:157 shift.left")
    near(rows[2].last().frame.right, 390f, "GeometryTest.kt:158 delete.right")
    near(CandidateRegionLayout(852f, Idiom.PHONE_LANDSCAPE).height, 62f, "GeometryTest.kt:336 landscape bar")
    near(CandidateRegionLayout(820f, Idiom.TABLET).height, 92f, "GeometryTest.kt:337 tablet bar")
}

private val CROSS_CHECKS = listOf(
    "Android/app/src/test/java/com/krysta1ll/meowpuut/android/GeometryTest.kt:122-129 (hit frames tile each row and meet between rows; re-checked on every case)",
    "Android/app/src/test/java/com/krysta1ll/meowpuut/android/GeometryTest.kt:154-158 (393 dp letters: q at x 3, width (393-6-54)/10, Shift at 3, Delete ends at 390)",
    "Android/app/src/test/java/com/krysta1ll/meowpuut/android/GeometryTest.kt:336-337 (bar 62 dp landscape, 92 dp tablet)",
)

fun main(args: Array<String>) {
    require(args.size == 2) { "usage: DumpKt <out-dir> <host-commit>" }
    val outDir = File(args[0]).also { it.mkdirs() }
    val commit = args[1]
    crossChecks()
    val pages = listOf(
        PageCase("pinyin", ctx(InputMode.PINYIN), 0x0000),
        PageCase("english", ctx(InputMode.PINYIN, english = true), 0x0000),
        PageCase("pinyin-expanded", ctx(InputMode.PINYIN, expanded = true), 0x0000),
        PageCase("zhuyin", ctx(InputMode.ZHUYIN), 0x0001),
        PageCase("zhuyin-english", ctx(InputMode.ZHUYIN, english = true), 0x0000),
        PageCase("zhuyin-symbols1", ctx(InputMode.ZHUYIN, page = 1), 0x0010),
        PageCase("zhuyin-symbols2", ctx(InputMode.ZHUYIN, page = 2), 0x0011),
        PageCase("zhuyin-initials", ctx(InputMode.ZHUYIN, dynamic = ZhuyinDynamic.Keys(ZhuyinDynamic.Page.INITIALS, setOf("ㄅ"))), 0x0002),
        PageCase("zhuyin-finals", ctx(InputMode.ZHUYIN, dynamic = ZhuyinDynamic.Keys(ZhuyinDynamic.Page.FINALS, setOf("ㄚ"))), 0x0003),
        PageCase("pinyin-symbols1", ctx(InputMode.PINYIN, page = 1), 0x0010),
        PageCase("english-symbols2", ctx(InputMode.PINYIN, english = true, page = 2), 0x0011),
        PageCase("japanese-symbols1", ctx(InputMode.JAPANESE, page = 1), 0x0010),
        PageCase("ninekey", ctx(InputMode.NINE_KEY), 0x0004),
        PageCase("ninekey-numbers", ctx(InputMode.NINE_KEY, page = KeyBuilder.NUMERIC_PAGE), 0x0005),
    )
    val sizes = listOf(
        Idiom.PHONE to 320f, Idiom.PHONE to 360f, Idiom.PHONE to 375f, Idiom.PHONE to 393f, Idiom.PHONE to 411f,
        Idiom.PHONE to 430f, Idiom.PHONE to 480f, Idiom.PHONE_LANDSCAPE to 800f, Idiom.PHONE_LANDSCAPE to 852f,
        Idiom.WIDE_PHONE to 600f, Idiom.WIDE_PHONE to 900f, Idiom.TABLET to 820f, Idiom.TABLET to 1024f,
    )
    var written = 0
    for (page in pages) for ((idiom, width) in sizes) for (cats in listOf(true, false)) {
        if (!cats && width !in listOf(393f, 852f, 820f)) continue
        val name = "${page.name}-${idiomName(idiom)}-${width.toInt()}-${if (cats) "cats" else "plain"}"
        File(outDir, "$name.json").writeText(case(name, page, idiom, width, cats, commit))
        written++
    }
    println("android: $written cases")
}

private fun case(name: String, page: PageCase, idiom: Idiom, width: Float, cats: Boolean, commit: String): String {
    val context = page.context
    // The cloud's rim (GlassOutline.CLOUD_BASE) where cats are shown, the capsule's 0 where not; 米米莫 and 莫莫 hug the
    // bar's ends (edgeHuggingCats, the classic-cloud skin) only at 393 dp, so both seatings are covered.
    val rim = if (cats) 0.16f else 0f
    val edge = cats && width == 393f
    val set = KeyBuilder.build(context)
    val rows = set.rows.size
    val baseRows = KeyMetrics.baseRows(context.mode)
    // KeyboardView.onMeasure (HOST_REF KeyboardView.kt:863-864): a wide phone's deck is capped at 768 dp, the keypads at 460.
    val deckWidth = if (idiom == Idiom.WIDE_PHONE) minOf(width, 768f) else width
    val keysWidth = set.layoutWidth(deckWidth)
    // KeyboardView.metrics() with no docked adjustment, no UGC theme, KeyboardHeight.STANDARD (KeyboardView.kt:717-723).
    val metrics = KeyMetrics.fitted(idiom, width, rows, baseRows, cats = cats)
    val region = CandidateRegionLayout(width, idiom, cats, rim, edge)
    val placed = KeyGrid.place(set.specs, keysWidth, set.referenceColumns, metrics)
    // KeyboardView.onLayout (KeyboardView.kt:911-916), safe-area insets 0: the bar at x 0, the keys centred under it.
    val deckX = (width - keysWidth) / 2
    val deckY = region.height
    val area = metrics.areaHeight(rows)

    // GeometryTest.kt:122-129 on every case: hit frames tile each row edge to edge and rows meet.
    var expectedTop = 0f
    for ((r, row) in placed.withIndex()) {
        if (row.first().hitFrame.left != 0f || row.last().hitFrame.right != keysWidth) throw Fail("$name row $r does not span the keys")
        for (i in 1 until row.size) if (row[i - 1].hitFrame.right != row[i].hitFrame.left) throw Fail("$name row $r seam $i")
        if (row.first().hitFrame.top != expectedTop) throw Fail("$name row $r top")
        expectedTop = row.first().hitFrame.bottom
    }
    near(expectedTop, area, "$name hit frames end at the area's bottom")

    // 字景's rows (KeyboardView.glyphLayout, KeyboardView.kt:438-442): the input mode's base grid, from the keyboard's top.
    val rowCenters = KeyMetrics.fitted(idiom, width, baseRows, baseRows, cats = cats).rowCenters(baseRows).map { it + deckY }

    val j = Json()
    j.raw("{\n  \"schema\": \"meowpuut-layout-fixture/1\",\n  \"case\": ${str(name)},\n  \"platform\": \"android\",\n")
    j.raw("  \"tolerance_pt\": 0.01,\n")
    j.raw("  \"input\": {\n")
    j.raw("    \"platform\": \"android\",\n")
    j.raw("    \"idiom\": ${str(idiomName(idiom))}, \"idiom_code\": ${idiomCode(idiom)},\n")
    j.raw("    \"orientation\": ${str(if (idiom == Idiom.PHONE_LANDSCAPE) "landscape" else if (idiom == Idiom.PHONE) "portrait" else "any")},\n")
    j.raw("    \"view_w\": ${num(width)}, \"view_h\": ${num(region.height + area)},\n")
    j.raw("    \"safe_area\": [0.0, 0.0, 0.0, 0.0],\n")
    j.raw("    \"ime\": ${str(context.mode.name.lowercase())}, \"english\": ${context.english}, \"page\": ${set.page}, \"page_id\": ${page.pageId},\n")
    j.raw("    \"form\": ${str(if (page.pageId == 0x0004) "nineKey" else "ime")}, \"floating\": false, \"handwriting\": false,\n")
    j.raw("    \"expanded\": ${context.expanded}, \"needs_globe\": ${context.needsGlobe}, \"emoji_lit\": ${context.emoji},\n")
    j.raw("    \"cats\": $cats, \"rim\": ${num(rim)}, \"edge_seating\": $edge,\n")
    j.raw("    \"key_height\": \"standard\", \"panel_height_delta\": null, \"text_size\": \"standard\",\n")
    j.raw("    \"rows\": $rows, \"base_rows\": $baseRows, \"reference_columns\": ${set.referenceColumns}, \"keys_width\": ${num(keysWidth)},\n")
    j.raw("    \"slots\": [\n")
    val slots = ArrayList<String>()
    for ((r, row) in set.rows.withIndex()) for ((c, key) in row.withIndex()) {
        slots += "      {\"row\": $r, \"col\": $c, \"role\": ${role(key)}, \"class\": ${klass(key)}, \"flags\": ${flags(key)}, " +
            "\"units\": ${num(set.specs[r].units[c])}, \"align\": ${alignCode(set.specs[r].alignment)}}"
    }
    j.raw(slots.joinToString(",\n"))
    j.raw("\n    ]\n")
    j.raw("  },\n")
    j.raw("  \"expect\": {\n")
    // `bar` is the glass frame, as MLY1.bar; the whole candidate region is `region1`.
    j.raw("    \"bar\": ${rect(region.glass)},\n")
    j.raw("    \"region1\": [0.0, 0.0, ${num(width)}, ${num(region.height)}],\n")
    j.raw("    \"deck\": [${num(deckX)}, ${num(deckY)}, ${num(keysWidth)}, ${num(area)}],\n")
    j.raw("    \"metrics\": {\"side_margin\": ${num(metrics.sideMargin)}, \"key_gap\": ${num(metrics.keyGap)}, \"key_height\": ${num(metrics.keyHeight)}, " +
        "\"row_gap\": ${num(metrics.rowGap)}, \"top_padding\": ${num(metrics.topPadding)}, \"bottom_padding\": ${num(metrics.bottomPadding)}, " +
        "\"area_height\": ${num(area)}, \"corner_radius\": ${num(metrics.cornerRadius)}},\n")
    j.raw("    \"rows\": [\n")
    j.raw(set.specs.mapIndexed { r, spec ->
        "      {\"row\": $r, \"align\": ${str(align(spec.alignment))}, \"refcols\": ${set.referenceColumns}, \"units\": ${list(spec.units.map(::num))}}"
    }.joinToString(",\n"))
    j.raw("\n    ],\n")
    j.raw("    \"keys\": [\n")
    val keys = ArrayList<String>()
    for ((r, row) in placed.withIndex()) for (p in row) {
        val key = set.rows[r][p.column]
        keys += "      {\"id\": \"r${r}c${p.column}\", \"row\": $r, \"col\": ${p.column}, \"role\": ${role(key)}, \"class\": ${klass(key)}, " +
            "\"flags\": ${flags(key)}, \"units\": ${num(set.specs[r].units[p.column])}, \"label\": ${str(key.label)}, " +
            "\"rect\": ${rect(p.frame, deckX, deckY)}, \"hit\": ${rect(p.hitFrame, deckX, deckY)}}"
    }
    j.raw(keys.joinToString(",\n"))
    j.raw("\n    ],\n")
    j.raw("    \"row_centers\": ${list(rowCenters.map(::num))},\n")
    j.raw("    \"glass\": ${rect(region.glass)},\n")
    j.raw("    \"candidate_row\": ${rect(region.row)},\n")
    j.raw("    \"chevron\": ${rect(region.chevron)},\n")
    j.raw("    \"candidate_target\": ${rect(region.candidateTarget(region.row))},\n")
    j.raw("    \"expand_target\": ${rect(region.expandTarget(region.chevron))},\n")
    j.raw("    \"max_candidate_width\": ${num(region.maximumCandidateWidth(region.row))},\n")
    j.raw("    \"pill_height\": ${num(region.pillHeight)}, \"font_size\": ${num(region.fontSize)}, \"status_font_size\": ${num(region.statusFontSize)}, \"bar_scale\": ${num(region.scale)},\n")
    if (edge) {
        j.raw("    \"edge_cats\": {\"mimimo\": ${rect(region.edgeCats[0].frame)}, \"momo\": ${rect(region.edgeCats[1].frame)}, \"tail\": ${rect(region.edgeTail)}},\n")
    } else {
        j.raw("    \"edge_cats\": null,\n")
    }
    // Android measures candidate cells with the device's TextPaint (CandidateBarView.layoutRow): no pure value (README).
    j.raw("    \"candidate_cells\": null\n")
    j.raw("  },\n")
    j.raw("  \"source\": {\n")
    j.raw("    \"generator\": \"crates/meowpuut-kdl/tests/fixtures/layout/gen/android/Dump.kt\",\n")
    j.raw("    \"host_repo\": \"Meowpuut-Android\", \"host_ref\": ${str(HOST_REF)}, \"host_commit\": ${str(commit)},\n")
    j.raw("    \"compiled\": [\"$IME/Geometry.kt\", \"$IME/Keys.kt\"],\n")
    j.raw("    \"composition\": [\"$IME/KeyboardView.kt:717-723 metrics()\", \"$IME/KeyboardView.kt:851-866 onMeasure\", " +
        "\"$IME/KeyboardView.kt:896-916 regionFor/onLayout\", \"$IME/KeyboardView.kt:438-442 glyphLayout row centres\", " +
        "\"$IME/KeyboardView.kt:687 setRows(base = KeyMetrics.baseRows(mode))\"],\n")
    j.raw("    \"cross_checks\": ${list(CROSS_CHECKS.map(::str))}\n")
    j.raw("  }\n}\n")
    return j.toString()
}
