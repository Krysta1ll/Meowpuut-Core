package com.krysta1ll.meowpuut.android.engine
import java.io.File
/** The PINYIN arm of Composer.rebuild from here on (release/android-26a049); the engine's answers come from android.py. */
fun main(a: Array<String>) {
    val out = StringBuilder()
    for (line in File(a[0]).readLines()) {
        // id, text, lower, core[text,consumed,kind;..], words, japanese[text,alias;..], whole, prefix[text,consumed]
        val c = line.split('\t')
        val lower = c[2]
        fun list(s: String) = if (s.isEmpty()) emptyList() else s.split('\u0001').map { it.split('\u0002') }
        val words = list(c[4]).map { it[0] }.toHashSet()
        val core = list(c[3]).mapIndexed { i, (t, n, k) -> CoreCandidate(t, i, n.toInt(), k == "1", k == "5") }
        val mixing = a[2] == "on"
        val japanese = if (mixing) list(c[5]).map { (t, alias) -> Candidate(t, CandidateKind.JAPANESE_WORD, consumed = lower.length, kanjiAlias = alias == "1") } else emptyList()
        val chinese = core.map { if (!it.exact && it.consumed >= lower.length && it.text in words) it.copy(exact = true) else it }
        val (late, early) = japanese.partition { it.kanjiAlias && words.isNotEmpty() }
        val word = early.firstOrNull()?.text
        val whole = if (mixing && japanese.isEmpty() && lower.length >= 2) c[6].ifEmpty { null } else null
        val prefix = if (mixing && lower.length >= 3) list(c[7]).firstOrNull()?.let { it[0] to it[1].toInt() } else null
        val r = CandidateMerge.pinyin(lower, lower, chinese, word, whole, prefix, if (mixing) Romaji.reading(lower) else null, (early.drop(1) + late).map { it.text })
        out.append(c[0]).append('\t').append(r.indexOfFirst { it.text == c[1] } + 1).append('\t').append(r.firstOrNull()?.text ?: "").append('\n')
    }
    File(a[1]).writeText(out.toString())
}
