//! Romaji → kana (Hepburn and the common keyboard spellings), for the
//! launcher's Japanese mode: `taberu` → たべる / タベル, `kitte` → きって,
//! `konnichiha` → こんにちは, `ra-men` → らーめん.

/// Longest spellings first is handled by trying 3, 2, then 1 letters.
const TABLE: &[(&str, &str)] = &[
    // three letters
    ("kya", "きゃ"),
    ("kyu", "きゅ"),
    ("kyo", "きょ"),
    ("sha", "しゃ"),
    ("shu", "しゅ"),
    ("sho", "しょ"),
    ("she", "しぇ"),
    ("shi", "し"),
    ("sya", "しゃ"),
    ("syu", "しゅ"),
    ("syo", "しょ"),
    ("cha", "ちゃ"),
    ("chu", "ちゅ"),
    ("cho", "ちょ"),
    ("che", "ちぇ"),
    ("chi", "ち"),
    ("tya", "ちゃ"),
    ("tyu", "ちゅ"),
    ("tyo", "ちょ"),
    ("cya", "ちゃ"),
    ("cyu", "ちゅ"),
    ("cyo", "ちょ"),
    ("tsu", "つ"),
    ("nya", "にゃ"),
    ("nyu", "にゅ"),
    ("nyo", "にょ"),
    ("hya", "ひゃ"),
    ("hyu", "ひゅ"),
    ("hyo", "ひょ"),
    ("mya", "みゃ"),
    ("myu", "みゅ"),
    ("myo", "みょ"),
    ("rya", "りゃ"),
    ("ryu", "りゅ"),
    ("ryo", "りょ"),
    ("gya", "ぎゃ"),
    ("gyu", "ぎゅ"),
    ("gyo", "ぎょ"),
    ("jya", "じゃ"),
    ("jyu", "じゅ"),
    ("jyo", "じょ"),
    ("zya", "じゃ"),
    ("zyu", "じゅ"),
    ("zyo", "じょ"),
    ("bya", "びゃ"),
    ("byu", "びゅ"),
    ("byo", "びょ"),
    ("pya", "ぴゃ"),
    ("pyu", "ぴゅ"),
    ("pyo", "ぴょ"),
    ("dya", "ぢゃ"),
    ("dyu", "ぢゅ"),
    ("dyo", "ぢょ"),
    ("xtu", "っ"),
    ("ltu", "っ"),
    ("xya", "ゃ"),
    ("xyu", "ゅ"),
    ("xyo", "ょ"),
    ("lya", "ゃ"),
    ("lyu", "ゅ"),
    ("lyo", "ょ"),
    ("thi", "てぃ"),
    ("dhi", "でぃ"),
    // two letters
    ("ka", "か"),
    ("ki", "き"),
    ("ku", "く"),
    ("ke", "け"),
    ("ko", "こ"),
    ("sa", "さ"),
    ("si", "し"),
    ("su", "す"),
    ("se", "せ"),
    ("so", "そ"),
    ("ta", "た"),
    ("ti", "ち"),
    ("tu", "つ"),
    ("te", "て"),
    ("to", "と"),
    ("na", "な"),
    ("ni", "に"),
    ("nu", "ぬ"),
    ("ne", "ね"),
    ("no", "の"),
    ("ha", "は"),
    ("hi", "ひ"),
    ("fu", "ふ"),
    ("hu", "ふ"),
    ("he", "へ"),
    ("ho", "ほ"),
    ("fa", "ふぁ"),
    ("fi", "ふぃ"),
    ("fe", "ふぇ"),
    ("fo", "ふぉ"),
    ("ma", "ま"),
    ("mi", "み"),
    ("mu", "む"),
    ("me", "め"),
    ("mo", "も"),
    ("ya", "や"),
    ("yu", "ゆ"),
    ("yo", "よ"),
    ("ra", "ら"),
    ("ri", "り"),
    ("ru", "る"),
    ("re", "れ"),
    ("ro", "ろ"),
    ("wa", "わ"),
    ("wo", "を"),
    ("ga", "が"),
    ("gi", "ぎ"),
    ("gu", "ぐ"),
    ("ge", "げ"),
    ("go", "ご"),
    ("za", "ざ"),
    ("zi", "じ"),
    ("ji", "じ"),
    ("zu", "ず"),
    ("ze", "ぜ"),
    ("zo", "ぞ"),
    ("ja", "じゃ"),
    ("ju", "じゅ"),
    ("jo", "じょ"),
    ("je", "じぇ"),
    ("da", "だ"),
    ("di", "ぢ"),
    ("du", "づ"),
    ("de", "で"),
    ("do", "ど"),
    ("ba", "ば"),
    ("bi", "び"),
    ("bu", "ぶ"),
    ("be", "べ"),
    ("bo", "ぼ"),
    ("pa", "ぱ"),
    ("pi", "ぴ"),
    ("pu", "ぷ"),
    ("pe", "ぺ"),
    ("po", "ぽ"),
    ("va", "ゔぁ"),
    ("vi", "ゔぃ"),
    ("vu", "ゔ"),
    ("ve", "ゔぇ"),
    ("vo", "ゔぉ"),
    ("xa", "ぁ"),
    ("xi", "ぃ"),
    ("xu", "ぅ"),
    ("xe", "ぇ"),
    ("xo", "ぉ"),
    ("la", "ぁ"),
    ("li", "ぃ"),
    ("lu", "ぅ"),
    ("le", "ぇ"),
    ("lo", "ぉ"),
    ("nn", "ん"),
    ("n'", "ん"),
    // one letter
    ("a", "あ"),
    ("i", "い"),
    ("u", "う"),
    ("e", "え"),
    ("o", "お"),
    ("-", "ー"),
];

/// Romaji as hiragana. `None` if it isn't romaji (no letters, or anything
/// that doesn't convert).
pub fn hiragana(input: &str) -> Option<String> {
    let s = input.trim().to_lowercase();
    if s.is_empty() || !s.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    'outer: while i < chars.len() {
        let c = chars[i];
        if c == ' ' {
            out.push(' ');
            i += 1;
            continue;
        }
        // "nn" before a vowel is ん + n…: konnichiha → こんにちは
        if c == 'n' && chars.get(i + 1) == Some(&'n') && chars.get(i + 2).is_some_and(|v| "aeiouy".contains(*v)) {
            out.push('ん');
            i += 1;
            continue;
        }
        // doubled consonant → small tsu (kk, tt, tch, …), but not nn
        if let Some(&next) = chars.get(i + 1) {
            let doubled = c == next || (c == 't' && next == 'c');
            if doubled && c.is_ascii_alphabetic() && !"aeioun".contains(c) {
                out.push('っ');
                i += 1;
                continue;
            }
        }
        for len in [3, 2, 1] {
            if i + len > chars.len() {
                continue;
            }
            let chunk: String = chars[i..i + len].iter().collect();
            if let Some((_, kana)) = TABLE.iter().find(|(r, _)| *r == chunk) {
                out.push_str(kana);
                i += len;
                continue 'outer;
            }
        }
        // n before a consonant (or at the end) is ん
        if c == 'n' && chars.get(i + 1).is_none_or(|n| !"aeiouy".contains(*n)) {
            out.push('ん');
            i += 1;
            continue;
        }
        return None;
    }
    Some(out)
}

/// The same in katakana (long vowels stay ー).
pub fn katakana(hira: &str) -> String {
    hira.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Kana → Hepburn romaji (katakana too; ー repeats the vowel before it).
pub fn romaji(kana: &str) -> String {
    const PAIRS: &[(&str, &str)] = &[
        ("きゃ", "kya"),
        ("きゅ", "kyu"),
        ("きょ", "kyo"),
        ("しゃ", "sha"),
        ("しゅ", "shu"),
        ("しょ", "sho"),
        ("しぇ", "she"),
        ("ちゃ", "cha"),
        ("ちゅ", "chu"),
        ("ちょ", "cho"),
        ("ちぇ", "che"),
        ("にゃ", "nya"),
        ("にゅ", "nyu"),
        ("にょ", "nyo"),
        ("ひゃ", "hya"),
        ("ひゅ", "hyu"),
        ("ひょ", "hyo"),
        ("みゃ", "mya"),
        ("みゅ", "myu"),
        ("みょ", "myo"),
        ("りゃ", "rya"),
        ("りゅ", "ryu"),
        ("りょ", "ryo"),
        ("ぎゃ", "gya"),
        ("ぎゅ", "gyu"),
        ("ぎょ", "gyo"),
        ("じゃ", "ja"),
        ("じゅ", "ju"),
        ("じょ", "jo"),
        ("じぇ", "je"),
        ("びゃ", "bya"),
        ("びゅ", "byu"),
        ("びょ", "byo"),
        ("ぴゃ", "pya"),
        ("ぴゅ", "pyu"),
        ("ぴょ", "pyo"),
        ("ふぁ", "fa"),
        ("ふぃ", "fi"),
        ("ふぇ", "fe"),
        ("ふぉ", "fo"),
        ("てぃ", "ti"),
        ("でぃ", "di"),
        ("ゔぁ", "va"),
        ("ゔぃ", "vi"),
        ("ゔぇ", "ve"),
        ("ゔぉ", "vo"),
    ];
    const SINGLE: &[(char, &str)] = &[
        ('あ', "a"),
        ('い', "i"),
        ('う', "u"),
        ('え', "e"),
        ('お', "o"),
        ('か', "ka"),
        ('き', "ki"),
        ('く', "ku"),
        ('け', "ke"),
        ('こ', "ko"),
        ('さ', "sa"),
        ('し', "shi"),
        ('す', "su"),
        ('せ', "se"),
        ('そ', "so"),
        ('た', "ta"),
        ('ち', "chi"),
        ('つ', "tsu"),
        ('て', "te"),
        ('と', "to"),
        ('な', "na"),
        ('に', "ni"),
        ('ぬ', "nu"),
        ('ね', "ne"),
        ('の', "no"),
        ('は', "ha"),
        ('ひ', "hi"),
        ('ふ', "fu"),
        ('へ', "he"),
        ('ほ', "ho"),
        ('ま', "ma"),
        ('み', "mi"),
        ('む', "mu"),
        ('め', "me"),
        ('も', "mo"),
        ('や', "ya"),
        ('ゆ', "yu"),
        ('よ', "yo"),
        ('ら', "ra"),
        ('り', "ri"),
        ('る', "ru"),
        ('れ', "re"),
        ('ろ', "ro"),
        ('わ', "wa"),
        ('を', "o"),
        ('ん', "n"),
        ('が', "ga"),
        ('ぎ', "gi"),
        ('ぐ', "gu"),
        ('げ', "ge"),
        ('ご', "go"),
        ('ざ', "za"),
        ('じ', "ji"),
        ('ず', "zu"),
        ('ぜ', "ze"),
        ('ぞ', "zo"),
        ('だ', "da"),
        ('ぢ', "ji"),
        ('づ', "zu"),
        ('で', "de"),
        ('ど', "do"),
        ('ば', "ba"),
        ('び', "bi"),
        ('ぶ', "bu"),
        ('べ', "be"),
        ('ぼ', "bo"),
        ('ぱ', "pa"),
        ('ぴ', "pi"),
        ('ぷ', "pu"),
        ('ぺ', "pe"),
        ('ぽ', "po"),
        ('ゔ', "vu"),
        ('ぁ', "a"),
        ('ぃ', "i"),
        ('ぅ', "u"),
        ('ぇ', "e"),
        ('ぉ', "o"),
        ('ゃ', "ya"),
        ('ゅ', "yu"),
        ('ょ', "yo"),
        ('ゎ', "wa"),
        ('。', "."),
        ('、', ","),
        ('？', "?"),
        ('！', "!"),
        ('　', " "),
        ('「', "\""),
        ('」', "\""),
        ('・', " "),
    ];
    // katakana → hiragana first
    let chars: Vec<char> = kana
        .chars()
        .map(|c| match c {
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect();
    let mut out = String::new();
    let mut i = 0;
    let mut double_next = false;
    while i < chars.len() {
        let c = chars[i];
        if c == 'っ' {
            double_next = true;
            i += 1;
            continue;
        }
        if c == 'ー' {
            if let Some(v) = out.chars().last().filter(|v| "aeiou".contains(*v)) {
                out.push(v);
            }
            i += 1;
            continue;
        }
        let pair: String = chars[i..(i + 2).min(chars.len())].iter().collect();
        let (syll, len) = match PAIRS.iter().find(|(k, _)| *k == pair) {
            Some((_, r)) => (r.to_string(), 2),
            None => match SINGLE.iter().find(|(k, _)| *k == c) {
                Some((_, r)) => (r.to_string(), 1),
                None => (c.to_string(), 1),
            },
        };
        if double_next {
            double_next = false;
            match syll.chars().next() {
                Some('c') => out.push('t'),
                Some(f) if f.is_ascii_alphabetic() && !"aeiou".contains(f) => out.push(f),
                _ => {}
            }
        }
        // ん before a vowel or y: n' (kon'ya)
        if out.ends_with('n')
            && chars.get(i.wrapping_sub(1)) == Some(&'ん')
            && syll.starts_with(['a', 'i', 'u', 'e', 'o', 'y'])
        {
            out.push('\'');
        }
        out.push_str(&syll);
        i += len;
    }
    out
}

/// Romaji for a sentence from its words and their readings, spaced the
/// usual way: verb endings join their stem (良い → yoi, して い ます →
/// shite imasu, お元気 → ogenki) and the particles は / へ / を read wa / e / o.
pub fn romaji_sentence(words: &[(String, String)]) -> String {
    const PARTICLES: &[&str] =
        &["は", "が", "を", "に", "で", "と", "も", "の", "へ", "や", "か", "ね", "よ", "な", "から", "まで", "より"];
    const ENDINGS: &[&str] =
        &["ます", "ました", "ません", "ませんでした", "たい", "たく", "ない", "なかった", "た", "て", "ている", "る"];
    // the copula and する stand on their own: 天気 です → tenki desu,
    // 勉強 して → benkyou shite
    const STANDALONE: &[&str] = &[
        "です",
        "でした",
        "でしょう",
        "だ",
        "だった",
        "じゃ",
        "では",
        "する",
        "して",
        "した",
        "します",
        "しました",
        "しない",
        "しよう",
    ];
    let is_kanji = |c: char| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF);
    let is_punct = |s: &str| s.chars().all(|c| "。、？！?!.,「」　 ".contains(c));
    let mut parts: Vec<String> = Vec::new();
    let mut prev_word = String::new();
    for (word, reading) in words {
        let reading = if reading.is_empty() { word.as_str() } else { reading.as_str() };
        if is_punct(word) {
            match parts.last_mut() {
                Some(last) => last.push_str(romaji(word).trim()),
                None => parts.push(romaji(word)),
            }
            prev_word.clear();
            continue;
        }
        let particle = PARTICLES.contains(&word.as_str());
        let roma = match word.as_str() {
            "は" => "wa".to_string(),
            "へ" => "e".to_string(),
            "を" => "o".to_string(),
            _ => romaji(reading),
        };
        let okurigana = !particle
            && !STANDALONE.contains(&word.as_str())
            && prev_word.chars().last().is_some_and(is_kanji)
            && !word.chars().any(is_kanji);
        let ending = !particle && ENDINGS.contains(&word.as_str());
        // honorific prefix: お元気 → ogenki
        let prefixed = matches!(prev_word.as_str(), "お" | "ご") && word.chars().next().is_some_and(is_kanji);
        match parts.last_mut() {
            Some(last) if okurigana || ending || prefixed => last.push_str(&roma),
            _ => parts.push(roma),
        }
        prev_word = word.clone();
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn to_romaji() {
        assert_eq!(romaji("きょう"), "kyou");
        assert_eq!(romaji("がっこう"), "gakkou");
        assert_eq!(romaji("まっちゃ"), "matcha");
        assert_eq!(romaji("こーひー"), "koohii");
        assert_eq!(romaji("コーヒー"), "koohii");
        assert_eq!(romaji("こんや"), "kon'ya");
        assert_eq!(romaji("しんぶん"), "shinbun");
    }

    #[test]
    fn sentences() {
        let s = w(&[
            ("今日", "きょう"),
            ("は", "は"),
            ("良", "よ"),
            ("い", "い"),
            ("天気", "てんき"),
            ("です", "です"),
            ("ね", "ね"),
        ]);
        assert_eq!(romaji_sentence(&s), "kyou wa yoi tenki desu ne");
        let s = w(&[
            ("日本語", "にほんご"),
            ("を", "を"),
            ("勉強", "べんきょう"),
            ("して", "して"),
            ("い", "い"),
            ("ます", "ます"),
            ("。", "。"),
        ]);
        assert_eq!(romaji_sentence(&s), "nihongo o benkyou shite imasu.");
        let s = w(&[("コーヒー", "こーひー"), ("を", "を"), ("飲", "の"), ("み", "み"), ("たい", "たい")]);
        assert_eq!(romaji_sentence(&s), "koohii o nomitai");
        let s = w(&[("お", "お"), ("元気", "げんき"), ("です", "です"), ("か", "か"), ("？", "？")]);
        assert_eq!(romaji_sentence(&s), "ogenki desu ka?");
    }

    #[test]
    fn converts() {
        assert_eq!(hiragana("taberu").as_deref(), Some("たべる"));
        assert_eq!(hiragana("kitte").as_deref(), Some("きって"));
        assert_eq!(hiragana("konnichiha").as_deref(), Some("こんにちは"));
        assert_eq!(hiragana("shinbun").as_deref(), Some("しんぶん"));
        assert_eq!(hiragana("kon'ya").as_deref(), Some("こんや"));
        assert_eq!(hiragana("matcha").as_deref(), Some("まっちゃ"));
        assert_eq!(hiragana("ra-men").as_deref(), Some("らーめん"));
        assert_eq!(hiragana("Tokyo").as_deref(), Some("ときょ"));
        assert_eq!(katakana("らーめん"), "ラーメン");
    }

    #[test]
    fn rejects() {
        assert_eq!(hiragana("hello world!"), None);
        assert_eq!(hiragana("123"), None);
        assert_eq!(hiragana("食べる"), None);
        assert_eq!(hiragana("xyz"), None);
    }
}
