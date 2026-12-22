// Build-only stand-ins for the Android app types Geometry.kt / Keys.kt reference but whose behaviour the
// layout fixtures do not read (sprites, glass outline, strings). The geometry itself is the app's own code.
package com.krysta1ll.meowpuut.android.ime

data class Words(val simplified: Boolean) {
    operator fun invoke(traditional: String, simplifiedText: String) = if (simplified) simplifiedText else traditional
}
enum class UgcBottomSlot { SYMBOLS, TOGGLE_LANG, EMOJI, COMMA, PERIOD, SPACE, RETURN }
enum class UgcCaseDisplay { AUTO, ALWAYS_UPPER, ALWAYS_LOWER }
enum class GlassShape { CAPSULE, WAVE, CLOUD }
object GlassOutline { fun contentBand(shape: GlassShape, h: Float) = Pair(0f, h) }
class Sprite(val anchorX: Float)
enum class Cat { MIMIMO, MOMO; fun classicSprite() = Sprite(0.5f) }
class CatPlacement(val cat: Cat, val sprite: Sprite, val frame: Box, val x: Float, val y: Float)
class CatStage(val width: Float, val height: Float, val glass: Box, val shape: GlassShape, val unit: Float, val room: Float,
               val row: Box, val arrow: Box, val arrowTouch: Box)
object ZhuyinDynamic {
    enum class Page { INITIALS, FINALS }
    data class Keys(val page: Page, val open: Set<String>)
    const val INITIALS = "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙ"
    const val MEDIALS = "ㄧㄨㄩ"
    const val FINALS = "ㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦ"
    const val TONES = "ˉˊˇˋ˙"
    fun key(label: Char): Char? = 'x'
}
