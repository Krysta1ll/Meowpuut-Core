#![forbid(unsafe_code)]
//! Numbers with a counter (一つ, 二枚, 三本, 五千円, 何時) for `OPTION_FORMS`. Any number goes with any counter, so
//! the image cannot list them: the kana is read as number words, each with the sound it takes before the next one
//! (いち and いっ), and one counter.

/// Counting words that are not a number and a counter.
const NATIVE: &[(&str, &str)] = &[
    ("ひとつ", "一つ"),
    ("ふたつ", "二つ"),
    ("みっつ", "三つ"),
    ("よっつ", "四つ"),
    ("いつつ", "五つ"),
    ("むっつ", "六つ"),
    ("ななつ", "七つ"),
    ("やっつ", "八つ"),
    ("ここのつ", "九つ"),
    ("ひとり", "一人"),
    ("ふたり", "二人"),
];

const DIGITS: &[(&str, char)] = &[
    ("いち", '一'),
    ("いっ", '一'),
    ("に", '二'),
    ("さん", '三'),
    ("よん", '四'),
    ("よ", '四'),
    ("し", '四'),
    ("ご", '五'),
    ("ろく", '六'),
    ("ろっ", '六'),
    ("なな", '七'),
    ("しち", '七'),
    ("はち", '八'),
    ("はっ", '八'),
    ("きゅう", '九'),
    ("く", '九'),
    ("なん", '何'),
];

/// Each unit is followed only by smaller ones, 万 by any.
const UNITS: &[(&str, char, u8)] = &[
    ("まん", '万', 4),
    ("せん", '千', 3),
    ("ぜん", '千', 3),
    ("ひゃく", '百', 2),
    ("びゃく", '百', 2),
    ("ぴゃく", '百', 2),
    ("ひゃっ", '百', 2),
    ("びゃっ", '百', 2),
    ("ぴゃっ", '百', 2),
    ("じゅう", '十', 1),
    ("じゅっ", '十', 1),
];

const COUNTERS: &[(&str, &str)] = &[
    ("まい", "枚"),
    ("ほん", "本"),
    ("ぼん", "本"),
    ("ぽん", "本"),
    ("こ", "個"),
    ("にん", "人"),
    ("めい", "名"),
    ("かい", "回"),
    ("かい", "階"),
    ("がい", "階"),
    ("じ", "時"),
    ("じかん", "時間"),
    ("じはん", "時半"),
    ("ふん", "分"),
    ("ぷん", "分"),
    ("びょう", "秒"),
    ("にち", "日"),
    ("にちかん", "日間"),
    ("しゅうかん", "週間"),
    ("がつ", "月"),
    ("かげつ", "ヶ月"),
    ("ねん", "年"),
    ("えん", "円"),
    ("さつ", "冊"),
    ("だい", "台"),
    ("はい", "杯"),
    ("ばい", "杯"),
    ("ぱい", "杯"),
    ("ひき", "匹"),
    ("びき", "匹"),
    ("ぴき", "匹"),
    ("さい", "歳"),
    ("ばん", "番"),
    ("ど", "度"),
    ("はく", "泊"),
    ("ぱく", "泊"),
];

/// Calls `each` with the written form of every way to read `kana` as a number and a counter.
pub(super) fn counted(kana: &str, each: &mut impl FnMut(&str)) {
    if let Some((_, written)) = NATIVE.iter().find(|(reading, _)| *reading == kana) {
        each(written);
    }
    read(kana, &mut String::new(), 5, false, each);
}

/// Reads on after `number`, whose last unit is of rank `unit` (5 before the first); `digit`: it ends in a digit.
fn read(kana: &str, number: &mut String, unit: u8, digit: bool, each: &mut impl FnMut(&str)) {
    let length = number.len();
    if length > 0 {
        for (reading, written) in COUNTERS {
            if *reading == kana {
                number.push_str(written);
                each(number);
                number.truncate(length);
            }
        }
    }
    for &(reading, written, rank) in UNITS {
        if let Some(rest) = kana.strip_prefix(reading).filter(|_| rank < unit && (digit || rank < 4)) {
            number.push(written);
            read(rest, number, rank, false, each);
            number.truncate(length);
        }
    }
    if digit {
        return;
    }
    for &(reading, written) in DIGITS {
        if let Some(rest) = kana.strip_prefix(reading) {
            number.push(written);
            read(rest, number, unit, true, each);
            number.truncate(length);
        }
    }
}
