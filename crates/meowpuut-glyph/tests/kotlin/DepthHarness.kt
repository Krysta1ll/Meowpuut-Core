package com.krysta1ll.meowpuut.android.ime.glyph

import java.io.File

/*
 * Writes glyph-depth-parity.json: the Android engine's own 縱深 picture, for the Rust port to replay.
 * Compiled standalone (no Gradle, no Android SDK) together with the Android-free model files, in their package so that
 * `internal` is reachable. Nothing here changes the engine.
 */

private sealed interface Op
private class R(val x: Double, val y: Double, val w: Double, val h: Double, val c: Int) : Op
private class T(val ch: String, val cx: Double, val cy: Double, val size: Int, val mono: Boolean, val c: Int, val weight: Int) : Op
private class E(val x: Double, val y: Double, val w: Double, val h: Double) : Op
private object End : Op

private class Rec : GlyphSink {
    val ops = ArrayList<Op>()
    override fun rect(x: Double, y: Double, w: Double, h: Double, color: Int) { ops += R(x, y, w, h, color) }
    override fun text(ch: String, cx: Double, cy: Double, size: Int, mono: Boolean, color: Int) { ops += T(ch, cx, cy, size, mono, color, 400) }
    override fun textW(ch: String, cx: Double, cy: Double, size: Int, mono: Boolean, color: Int, weight: Int) { ops += T(ch, cx, cy, size, mono, color, weight) }
    override fun erase(x: Double, y: Double, w: Double, h: Double) { ops += E(x, y, w, h) }
    override fun layerEnd() { ops += End }
}

private fun num(d: Double): String { require(d.isFinite()) { "not finite: $d" }; return d.toString() }

/** One layer pass (the instructions up to a LayerEnd): counts and sums the Rust test recomputes the same way. */
private fun segments(ops: List<Op>): String {
    val out = StringBuilder("[")
    var nR = 0; var nT = 0; var nE = 0; var aR = 0.0; var cR = 0L; var xR = 0L; var yR = 0L
    var tCP = 0L; var tX = 0L; var tY = 0L; var tC = 0L; var tS = 0L; var tW = 0L; var tM = 0; var eX = 0.0; var eY = 0.0
    var first = true
    fun flush() {
        if (!first) out.append(",")
        first = false
        out.append("[$nR,$nT,$nE,${num(aR)},$cR,$xR,$yR,$tCP,$tX,$tY,$tC,$tS,$tW,$tM,${num(eX)},${num(eY)}]")
        nR = 0; nT = 0; nE = 0; aR = 0.0; cR = 0; xR = 0; yR = 0; tCP = 0; tX = 0; tY = 0; tC = 0; tS = 0; tW = 0; tM = 0; eX = 0.0; eY = 0.0
    }
    for (o in ops) when (o) {
        is R -> { nR++; aR += o.w * o.h; cR += (o.c.toLong() and 0xFFFFFFFFL) % 1000003; xR += Math.round(o.x * 10) % 997; yR += Math.round(o.y * 10) % 991 }
        is T -> {
            nT++; tCP += if (o.ch.isEmpty()) 0 else o.ch.codePointAt(0) % 1009; tX += Math.round(o.cx * 10) % 997; tY += Math.round(o.cy * 10) % 991
            tC += (o.c.toLong() and 0xFFFFFFFFL) % 1000003; tS += o.size; tW += o.weight; if (o.mono) tM++
        }
        is E -> { nE++; eX += o.x; eY += o.y }
        End -> flush()
    }
    flush()
    return out.append("]").toString()
}

private val layout = GlyphLayout(393.0, 298.0, doubleArrayOf(109.0, 163.0, 217.0, 271.0), 32.0, 57.0, 34.0, 46.0,
    skylineFloor = 0.0, lift = GlyphSeam.LIFT, inset = GlyphSeam.INSET)

private fun world(dark: Boolean, level: Int, pos: Int): GlyphWorld {
    val theme = GlyphTheme(dark = dark, level = level).also { it.deep = true }
    val w = GlyphWorld(theme, { -1 }, { 0L })
    w.target = pos; w.pos = pos.toDouble(); w.epoch = 4 + pos % 13; w.tick = 100
    return w
}

/** The picture, whole or with the land laid in strips the way GlyphLayerStrips lays them (drawn in place, at the same whole cells). */
private fun frame(scene: Int, dark: Boolean, level: Int, pos: Int, strips: Boolean, pools: GlyphPools, fore: Double? = null): List<Op> {
    val w = world(dark, level, pos)
    val s = GlyphScape(w, pools)
    s.wear(scene, layout)
    w.gain = s.walkGain()
    s.hush(false, true)
    s.foreFix = fore
    val c = GlyphColors.of(dark)
    if (strips) {
        val strippable = s.strippableLayers()
        s.layerBlit = { l, g ->
            if (strippable.any { it === l }) {
                val want = Math.floor(w.run * l.spec.speed * 8 / l.cell).toInt()
                val cols = Math.ceil(s.width / l.cell).toInt()
                s.renderStrip(l, g, c, want, 0, cols + GlyphScape.STRIP_MARGIN_CELLS, s.stripBand(l))
                true
            } else false
        }
    }
    val rec = Rec()
    s.draw(rec, c)
    return rec.ops
}

/** The samplers with depth: per layer (as the first parity file has them, from -18 down), the sky, the ground. */
private fun samplers(scene: Int, dark: Boolean, level: Int, pos: Int, pools: GlyphPools): String {
    val w = world(dark, level, pos)
    val s = GlyphScape(w, pools)
    s.wear(scene, layout)
    w.gain = s.walkGain()
    s.prepare()
    val b = StringBuilder("{\"gain\":${num(w.gain)},\"motionKey\":${s.motionKey()},\"groundY\":${num(s.groundTop)},\"layers\":[")
    s.layers.forEachIndexed { k, l ->
        if (k > 0) b.append(",")
        var cnt = 0; var neg = 0; var sum = 0.0; var wsum = 0.0; var rsum = 0.0
        var i = 0
        while (i < l.n) {
            var py = -18
            while (py < 298) {
                val d = s.sampleLayer(l, i, py.toDouble()); cnt++
                if (d < 0) neg++ else { sum += d; wsum += d * (Math.floorMod(i * 7 + py, 13) + 1) }
                py += 12
            }
            i += 3
        }
        for (i2 in 0 until l.n) rsum += l.ridge[i2]
        b.append("{\"n\":${l.n},\"cell\":${l.cell},\"m\":${l.m},\"sub\":${num(l.sub)},\"air\":${num(l.air)},\"offI\":${l.offI},\"minY\":${num(l.minY)},\"cnt\":$cnt,\"neg\":$neg,\"sum\":${num(sum)},\"wsum\":${num(wsum)},\"rsum\":${num(rsum)}}")
    }
    var sum = 0.0; var wsum = 0.0
    var i = 0
    while (i < s.skyLayer.n) {
        var py = -18
        while (py < 298) { val d = s.sampleSky(i, py.toDouble()); sum += d; wsum += d * (Math.floorMod(i * 7 + py, 13) + 1); py += 12 }
        i += 3
    }
    b.append("],\"sky\":{\"n\":${s.skyLayer.n},\"offI\":${s.skyOffset},\"sum\":${num(sum)},\"wsum\":${num(wsum)}}")
    if (s.groundKind != null) {
        var gs = 0.0; var gw = 0.0
        var ux = -300
        while (ux <= 300) {
            for (row in 0 until 30) { val d = s.sampleGround(ux.toDouble(), row, row / 30.0, ux + 200.0); gs += d; gw += d * (Math.floorMod(row * 7 + ux, 13) + 1) }
            ux += 25
        }
        b.append(",\"ground\":{\"sum\":${num(gs)},\"wsum\":${num(gw)}}")
    }
    val geo = s.groundGeometry()
    if (geo != null) b.append(",\"geo\":{\"cell\":${geo.cell},\"m\":${geo.m},\"rows\":${geo.rows},\"cols\":${geo.cols},\"rowAt\":${geo.rowAt.sum()},\"rowAtN\":${geo.rowAt.size}}")
    return b.append("}").toString()
}

/** A deep engine through keys, feet coming down and ticks: what each call answers and where everything is. */
private fun trace(scene: Int, level: Int, pools: GlyphPools): String {
    val e = GlyphEngine(pools, { -1 }, { 0L })
    e.theme.deep = true
    e.configure(false, level, false, false, false)
    e.setLayout(layout)
    e.force(scene)
    e.prime(3)
    val b = StringBuilder("[")
    for (t in 0 until 120) {
        val key = t % 5 == 0 && t < 60
        if (key) e.key(GlyphKey.LETTER, 100.0, 200.0, false, "a")
        val landed = if (t % 5 == 2 && t < 60) (if (e.land()) 1 else 0) else -1
        val stepped = e.step()
        val f = e.front()
        val cats = f.cats.joinToString(",") { "\"${it.pose}/${it.face}/${it.x}/${it.feetY}/${it.hopY}/${it.night}\"" }
        if (t > 0) b.append(",")
        b.append("{\"land\":$landed,\"step\":$stepped,\"busy\":${e.busy()},\"pos\":${num(e.world.pos)},\"target\":${e.world.target},\"epoch\":${e.world.epoch},\"coast\":${num(e.world.coast)},\"key\":${e.scape.motionKey()},\"cats\":[$cats]}")
    }
    return b.append("]").toString()
}

fun main(args: Array<String>) {
    val pools = GlyphPools()
    val out = StringBuilder()
    out.append("{\"note\":\"written by the Android engine itself (GlyphScape with deep on), compiled standalone; do not edit by hand\",\"frames\":[")
    var nf = 0
    for (scene in 0 until GlyphScenes.ALL.size) for (dark in listOf(false, true)) for (level in 1..3) for (pos in listOf(0, 1234)) {
        val modes = if (level <= 2) listOf(false, true) else listOf(false)
        for (strips in modes) {
            if (nf++ > 0) out.append(",")
            out.append("{\"sc\":$scene,\"dark\":$dark,\"level\":$level,\"pos\":$pos,\"strips\":$strips,\"segs\":${segments(frame(scene, dark, level, pos, strips, pools))}}")
        }
    }
    // what passes in front, held in view (it is out of view at the road positions above)
    for (scene in 0 until GlyphScenes.ALL.size) for (dark in listOf(false, true)) {
        out.append(",{\"sc\":$scene,\"dark\":$dark,\"level\":2,\"pos\":777,\"strips\":true,\"fore\":0.3,\"segs\":${segments(frame(scene, dark, 2, 777, true, pools, 0.3))}}")
        nf++
    }
    out.append("],\"samplers\":[")
    var ns = 0
    for (scene in 0 until GlyphScenes.ALL.size) for (dark in listOf(false, true)) for (level in 1..3) for (pos in listOf(0, 1234)) {
        if (ns++ > 0) out.append(",")
        out.append("{\"sc\":$scene,\"dark\":$dark,\"level\":$level,\"pos\":$pos,\"s\":${samplers(scene, dark, level, pos, pools)}}")
    }
    out.append("],\"traces\":[")
    var nt = 0
    for (scene in listOf(0, 1, 7, 9)) for (level in 1..2) {
        if (nt++ > 0) out.append(",")
        out.append("{\"sc\":$scene,\"level\":$level,\"ticks\":${trace(scene, level, pools)}}")
    }
    out.append("]}")
    File(args[0]).writeText(out.toString())
    // Debug: one frame's instructions in full, to find where a replay parts from it.
    System.getenv("DUMP")?.split(",")?.map { it.toInt() }?.let { (sc, dk, lv, ps, st) ->
        val ops = frame(sc, dk == 1, lv, ps, st == 1, pools)
        File(args[0] + ".dump").writeText(ops.joinToString("\n") { o ->
            when (o) {
                is R -> "R ${o.x} ${o.y} ${o.w} ${o.h} ${o.c.toLong() and 0xFFFFFFFFL}"
                is T -> "T ${o.ch} ${o.cx} ${o.cy} ${o.size} ${o.mono} ${o.c.toLong() and 0xFFFFFFFFL} ${o.weight}"
                is E -> "E ${o.x} ${o.y} ${o.w} ${o.h}"
                End -> "END"
            }
        })
    }
    println("frames $nf samplers $ns traces $nt")
}
