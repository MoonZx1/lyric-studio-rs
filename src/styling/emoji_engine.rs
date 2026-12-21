use crate::types::LyricLine;
use icu_segmenter::options::WordBreakInvariantOptions;
use icu_segmenter::{WordSegmenter, WordSegmenterBorrowed};
use regex::Regex;
use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;

struct Rule {
    regex: Regex,
    emoji: &'static str,
    weight: f64,
    mood: &'static str,
}

struct ArtistHint {
    regex: Regex,
    mood: &'static str,
    weight: f64,
}

#[derive(Debug, Clone)]
pub struct MoodInfo {
    pub mood: &'static str,
    pub badge: &'static str,
}

fn mood_palette(mood: &str) -> &'static [&'static str] {
    match mood {
        "dark" => &["🌑", "🥀", "🍷", "⛓️", "🖤", "🕯️"],
        "sad" => &["🥀", "🌧️", "🫧", "🕯️", "💔", "🌫️"],
        "romantic" => &["🤍", "🦋", "✨", "🌙", "🫶", "🌸"],
        "hype" => &["🔥", "⚡", "💎", "🏁", "👑", "🪩"],
        "dreamy" => &["✨", "🌌", "☁️", "🌙", "🪐", "💫"],
        _ => &["🎧", "🌙", "✨", "💫", "🤍", "🎵"],
    }
}

fn mood_badge(mood: &str) -> &'static str {
    match mood {
        "dark" => "DARK 🌑",
        "sad" => "SAD 🥀",
        "romantic" => "ROMANTIC 🤍",
        "hype" => "HYPE 🔥",
        "dreamy" => "DREAMY 🌌",
        _ => "CHILL 🎧",
    }
}

fn rule(pattern: &str, emoji: &'static str, weight: f64, mood: &'static str) -> Rule {
    Rule {
        regex: Regex::new(pattern).expect("valid emoji rule regex"),
        emoji,
        weight,
        mood,
    }
}

static PHRASE_RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        // Heartbreak / Negated love & happiness
        rule(r"(?i)\b(?:don'?t|do not|never|no longer|stop(?:ped)?|can'?t|won'?t|not in)\s+lov(?:e|ing)\b", "💔", 14.0, "sad"),
        rule(r"(?i)\b(?:out of love|fell out of love|broken heart|heart\s*break|heart\s*broke|broke(?:n)? my heart|break my heart|tear(?:ing)? me apart|falling apart)\b", "💔", 14.0, "sad"),
        rule(r"(?i)\b(?:not happy|can'?t smile|fake smile|no more tears|cry(?:ing)? myself|drowning in tears)\b", "🥀", 13.0, "sad"),
        rule(r"(?i)\b(?:let(?:ting)? go|walk(?:ing)? away|fade(?:d)? away|say goodbye|moved on|left me|leave me alone|all alone|so lonely|so empty)\b", "🥀", 12.0, "sad"),
        rule(r"(?i)\b(?:miss(?:ing)? you|miss me|wish you were|come back to me|without you)\b", "🥺", 12.0, "sad"),
        // Dark / Moody / Late night
        rule(r"(?i)\b(?:dark side|in the dark|after dark|after hours|late night|all night|midnight|3\s*a\.?m\.?|2\s*a\.?m\.?|4\s*a\.?m\.?)\b", "🌑", 12.0, "dark"),
        rule(r"(?i)\b(?:red light|neon light|black heart|cold blood|bad guy|bad girl|lose control|lost my mind|out of my mind|mind games)\b", "🖤", 11.0, "dark"),
        rule(r"(?i)\b(?:sweet poison|toxic love|play with fire|devil in|my demons|inner demons|haunt(?:ing)? me)\b", "⛓️", 11.0, "dark"),
        rule(r"(?i)\b(?:red wine|pour(?:ing)? up|sip(?:ping)? on|champagne|hennessy|whiskey|tequila)\b", "🍷", 11.0, "dark"),
        // Romantic / Affection
        rule(r"(?i)\b(?:fall(?:ing)? in love|in love with|i love you|love you so|madly in love|true love|sweet love)\b", "❤️", 12.0, "romantic"),
        rule(r"(?i)\b(?:hold me|hold my hand|by my side|next to me|stay with me|never let go|you and me|you & me|be mine|my baby|my darling)\b", "🫶", 11.0, "romantic"),
        rule(r"(?i)\b(?:kiss me|kissing you|on your lips|touch my|in your arms|wrap(?:ped)? around)\b", "😘", 11.0, "romantic"),
        rule(r"(?i)\b(?:butterflies|soulmate|forever with|my angel|my everything)\b", "🦋", 11.0, "romantic"),
        // Hype / Flex / Speed
        rule(r"(?i)\b(?:on fire|burn(?:ing)? it down|light it up|set it off|turn it up|turn up)\b", "🔥", 11.0, "hype"),
        rule(r"(?i)\b(?:fast lane|top speed|full speed|ride or die|pull(?:ing)? up|skrrt|lamborghini|ferrari|porsche|mclaren|bugatti|rari)\b", "🏎️", 11.0, "hype"),
        rule(r"(?i)\b(?:starboy|superstar|rockstar|king of|queen of|crown me|take the crown)\b", "👑", 11.0, "hype"),
        rule(r"(?i)\b(?:dance floor|move your body|shake it|party all|hands up|drop the bass)\b", "🪩", 10.0, "hype"),
        // Dreamy / Cosmic
        rule(r"(?i)\b(?:under the stars|shooting star|starlight|outer space|milky way|galaxy|universe)\b", "🌌", 11.0, "dreamy"),
        rule(r"(?i)\b(?:moonlight|under the moon|full moon|crescent moon)\b", "🌙", 11.0, "dreamy"),
        rule(r"(?i)\b(?:in my dreams|sweet dreams|daydream|dreaming of|floating away|cloud nine|on cloud 9)\b", "☁️", 10.0, "dreamy"),
        // Thai phrases (negated love given high weight so "ไม่รักเธอ" never flips to ❤️ even under anti-repeat)
        rule(r"(?:ไม่รัก|หมดรัก|ไม่เคยรัก)", "💔", 25.0, "sad"),
        rule(r"(?:เลิกกัน|อกหัก|ใจสลาย|ใจพัง|หัวใจแตก|ช้ำใจ|เจ็บปวด|เจ็บเจียนตาย)", "💔", 13.0, "sad"),
        rule(r"(?:คิดถึง|อยากเจอ|โหยหา|รอเธอ|รอคอย)", "🥺", 11.0, "sad"),
        rule(r"(?:ร้องไห้|น้ำตา|เสียน้ำตา|สะอื้น|เสียใจ|เศร้าใจ|โดดเดี่ยว|เดียวดาย|เหงาใจ|ว่างเปล่า)", "🥀", 11.0, "sad"),
        rule(r"(?:ปล่อยไป|จากไป|ลาจาก|ลืมเธอ|ลืมไม่ได้|ความทรงจำ|อดีต)", "🌫️", 10.0, "sad"),
        rule(r"(?:รักเธอ|รักนะ|รักมาก|หลงรัก|ตกหลุมรัก|คลั่งรัก|หัวใจฉัน|กอดฉัน|กอดเธอ|เคียงข้าง)", "❤️", 11.0, "romantic"),
        rule(r"(?:คืนนี้|กลางคืน|ค่ำคืน|เที่ยงคืน|ตีสอง|ตีสาม|ราตรี)", "🌃", 10.0, "dark"),
        rule(r"(?:ความมืด|ด้านมืด|เงามืด|ปีศาจ|ยาพิษ)", "🌑", 11.0, "dark"),
        rule(r"(?:สายฝน|ฝนตก|หน้าฝน|เปียกปอน)", "🌧️", 10.0, "sad"),
        rule(r"(?:ดวงดาว|ท้องฟ้า|จักรวาล|กาแล็กซี|ความฝัน|ฝันดี|ล่องลอย)", "🌌", 10.0, "dreamy"),
        rule(r"(?:ดวงจันทร์|พระจันทร์|แสงจันทร์)", "🌙", 10.0, "dreamy"),
        // Japanese phrases/words
        rule(r"(?:愛してる|大好き|恋してる|愛して)", "❤️", 11.0, "romantic"),
        rule(r"(?:失恋|さよなら|さようなら|バイバイ|別れ)", "🥀", 11.0, "sad"),
        rule(r"(?:寂しい|悲しい|切ない|泣いて|涙|痛い|苦しい|孤独)", "💧", 10.0, "sad"),
        rule(r"(?:会いたい|恋しい)", "🥺", 10.0, "sad"),
        rule(r"(?:真夜中|夜更け|闇|暗闇)", "🌑", 10.0, "dark"),
        rule(r"(?:星空|銀河|宇宙|夢の中)", "🌌", 10.0, "dreamy"),
        // Korean phrases/words
        rule(r"(?:사랑해|사랑한|좋아해|설레)", "❤️", 11.0, "romantic"),
        rule(r"(?:보고\s*싶|그리워|그리움)", "🥺", 11.0, "sad"),
        rule(r"(?:이별|헤어져|헤어지|떠나|부서진)", "💔", 11.0, "sad"),
        rule(r"(?:눈물|울어|슬퍼|아파|외로워|혼자)", "😢", 10.0, "sad"),
        rule(r"(?:어둠|새벽|한밤중)", "🌑", 10.0, "dark"),
    ]
});

static EN_WORD_RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let groups: &[(&[&str], &str, f64, &str)] = &[
        // Dark / Moody
        (&["dark", "darkness", "shadow", "shadows", "midnight", "eclipse", "abyss", "void", "noir"], "🌑", 7.0, "dark"),
        (&["demon", "demons", "devil", "sin", "sins", "sinner", "hell", "wicked", "evil", "curse", "cursed", "haunt", "haunted"], "😈", 7.0, "dark"),
        (&["poison", "venom", "toxic", "chains", "chained", "trapped", "cage", "prison", "obsessed", "obsession"], "⛓️", 7.0, "dark"),
        (&["blood", "bleed", "bleeding", "scar", "scars", "blade", "knife", "dagger", "murder", "kill", "killer"], "🩸", 7.0, "dark"),
        (&["wine", "whiskey", "vodka", "tequila", "hennessy", "liquor", "drunk", "wasted", "sober", "sip", "sipping", "drink", "drinking", "bottle"], "🍷", 6.0, "dark"),
        (&["smoke", "smoking", "cigarette", "ash", "ashes", "haze", "faded", "high"], "🚬", 6.0, "dark"),
        (&["ghost", "ghosts", "phantom", "spirit", "dead", "dying", "grave", "death", "die"], "👻", 6.0, "dark"),
        (&["black", "obsidian", "cold", "numb", "frozen"], "🖤", 5.0, "dark"),
        (&["night", "nights", "tonight", "city", "streets", "neon", "downtown", "skyline"], "🌃", 5.0, "dark"),
        // Sad / Heartbreak
        (&["heartbreak", "heartache", "broken", "shattered", "betray", "betrayed", "hurt", "hurting", "pain", "painful", "ache", "aching", "agony"], "💔", 8.0, "sad"),
        (&["cry", "crying", "cried", "sob", "sobbing", "weep", "weeping"], "😭", 7.0, "sad"),
        (&["tear", "tears", "teardrop", "teardrops", "sad", "sadness", "sorrow", "grief", "miserable", "depressed", "lonely", "loneliness"], "😢", 7.0, "sad"),
        (&["miss", "missing", "missed", "longing", "sorry", "forgive", "regret", "please"], "🥺", 6.0, "sad"),
        (&["alone", "empty", "hollow", "lost", "goodbye", "farewell", "gone", "leaving", "left", "apart", "distant", "memories", "memory", "yesterday"], "🥀", 6.0, "sad"),
        (&["rain", "raining", "rainy", "raindrops", "storm", "stormy", "thunder", "pouring"], "🌧️", 6.0, "sad"),
        // Romantic / Warm
        (&["love", "loving", "loved", "lover", "lovers", "adore", "romance", "romantic"], "❤️", 7.0, "romantic"),
        (&["heart", "hearts", "heartbeat", "pulse", "chest", "soul", "feelings"], "💖", 6.0, "romantic"),
        (&["kiss", "kisses", "kissing", "kissed", "lips", "touch", "touching", "whisper", "whispering", "breath", "breathe"], "😘", 6.0, "romantic"),
        (&["baby", "babe", "darling", "honey", "sweetheart", "angel", "gorgeous", "beautiful", "pretty", "cute", "sweet"], "🤍", 5.0, "romantic"),
        (&["rose", "roses", "flower", "flowers", "bloom", "blooming", "petal", "petals", "blossom"], "🌹", 6.0, "romantic"),
        (&["butterfly", "butterflies", "wings", "fly", "flying", "soar"], "🦋", 6.0, "romantic"),
        (&["forever", "always", "promise", "together", "yours", "mine", "hold", "holding", "embrace", "hug"], "🫶", 5.0, "romantic"),
        (&["smile", "smiling", "smiled", "happy", "happiness", "joy", "bliss", "laugh", "laughing", "laughter"], "😊", 5.0, "romantic"),
        // Hype / Flex / Party
        (&["fire", "flame", "flames", "burn", "burning", "blazing", "inferno", "heat", "hot"], "🔥", 7.0, "hype"),
        (&["lightning", "electric", "electricity", "spark", "sparks", "shock", "voltage", "energy", "power", "lit"], "⚡", 7.0, "hype"),
        (&["diamond", "diamonds", "icy", "ice", "bling", "chain", "chains", "rolex", "vvs", "jewels", "crystal", "luxury"], "💎", 7.0, "hype"),
        (&["money", "cash", "rich", "wealth", "million", "millions", "billion", "dollar", "dollars", "bands", "racks", "paid", "gucci", "prada", "chanel", "louis"], "💸", 7.0, "hype"),
        (&["king", "queen", "crown", "throne", "royal", "boss", "legend", "champion", "win", "winner", "winning", "goat"], "👑", 7.0, "hype"),
        (&["car", "cars", "coupe", "whip", "drive", "driving", "speed", "speeding", "fast", "race", "racing", "drift", "engine", "highway", "road"], "🏎️", 6.0, "hype"),
        (&["dance", "dancing", "danced", "groove", "vibe", "vibing", "rhythm", "beat", "bass", "club", "party", "disco"], "🪩", 6.0, "hype"),
        (&["gold", "golden", "trophy", "medal", "shine", "shining", "glow", "glowing"], "✨", 5.0, "hype"),
        (&["cool", "smooth", "swag", "flex", "flexing", "drip", "fresh", "savage", "wild", "crazy", "insane"], "😎", 5.0, "hype"),
        // Dreamy / Sky / Nature / Time
        (&["moon", "lunar", "crescent"], "🌙", 7.0, "dreamy"),
        (&["star", "stars", "starry", "constellation", "cosmos", "cosmic", "galaxy", "universe", "planet", "planets", "saturn", "mars", "space", "orbit"], "🌌", 7.0, "dreamy"),
        (&["dream", "dreams", "dreaming", "dreamed", "fantasy", "wonder", "wonderland", "magic", "magical", "spell", "illusion"], "✨", 6.0, "dreamy"),
        (&["sky", "skies", "cloud", "clouds", "cloudy", "heaven", "paradise", "float", "floating", "drift", "drifting"], "☁️", 6.0, "dreamy"),
        (&["sun", "sunny", "sunshine", "sunlight", "sunrise", "sunset", "dawn", "daylight", "summer", "morning"], "☀️", 6.0, "dreamy"),
        (&["ocean", "sea", "wave", "waves", "tide", "tides", "water", "river", "beach", "island", "swim", "drown", "drowning"], "🌊", 6.0, "dreamy"),
        (&["snow", "snowing", "winter", "frost", "freeze", "freezing", "chill"], "❄️", 6.0, "dreamy"),
        (&["time", "clock", "hour", "hours", "minute", "minutes", "second", "seconds", "ticking", "wait", "waiting", "late", "slow"], "⏳", 5.0, "chill"),
        (&["eyes", "eye", "look", "looking", "stare", "staring", "see", "vision", "mirror", "reflection"], "👁️", 5.0, "dark"),
        (&["mind", "head", "think", "thinking", "thought", "thoughts", "wonder", "secret", "secrets", "silence", "quiet"], "💭", 5.0, "dreamy"),
        (&["song", "music", "melody", "sing", "singing", "voice", "radio", "stereo", "sound", "volume", "play", "playing"], "🎧", 5.0, "chill"),
        (&["phone", "call", "calling", "text", "texting", "ring", "ringing", "message"], "📱", 5.0, "chill"),
        (&["world", "earth", "globe", "collide", "crash", "crashing", "fall", "falling"], "🪐", 5.0, "dreamy"),
    ];

    groups
        .iter()
        .map(|(words, emoji, weight, mood)| {
            let pat = format!(r"(?i)\b(?:{})\b", words.join("|"));
            rule(&pat, emoji, *weight, mood)
        })
        .collect()
});

static NON_LATIN_RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        // Thai
        rule(r"รัก", "❤️", 6.0, "romantic"),
        rule(r"หัวใจ|ใจเต้น", "💖", 6.0, "romantic"),
        rule(r"จูบ|กอด", "😘", 6.0, "romantic"),
        rule(r"ยิ้ม|สุข|หัวเราะ", "😊", 5.0, "romantic"),
        rule(r"เจ็บ|ช้ำ|แผล|พัง", "💔", 7.0, "sad"),
        rule(r"เหงา|เศร้า|ท้อ|เหนื่อย", "🥀", 6.0, "sad"),
        rule(r"ฝน|เปียก", "🌧️", 6.0, "sad"),
        rule(r"มืด|เงา|ดำ|หนาว", "🌑", 6.0, "dark"),
        rule(r"เมา|เหล้า|ไวน์|ดื่ม", "🍷", 6.0, "dark"),
        rule(r"ไฟ|ร้อน|เผา|เดือด", "🔥", 6.0, "hype"),
        rule(r"เต้น|มันส์|ปาร์ตี้", "🪩", 6.0, "hype"),
        rule(r"เงิน|รวย|ทอง|เพชร", "💎", 6.0, "hype"),
        rule(r"ดาว|แสง|ระยิบ", "⭐", 6.0, "dreamy"),
        rule(r"จันทร์|คืน", "🌙", 6.0, "dreamy"),
        rule(r"ฟ้า|เมฆ|ลม", "☁️", 5.0, "dreamy"),
        rule(r"ทะเล|คลื่น|น้ำ", "🌊", 6.0, "dreamy"),
        rule(r"ฝัน|ลอย|เวลา", "✨", 5.0, "dreamy"),
        rule(r"ดอกไม้|กุหลาบ", "🌹", 6.0, "romantic"),
        rule(r"เพลง|เสียง|ฟัง", "🎧", 5.0, "chill"),
        // Japanese
        rule(r"愛|恋|好き", "❤️", 6.0, "romantic"),
        rule(r"心|胸", "💖", 5.0, "romantic"),
        rule(r"涙|泣", "💧", 6.0, "sad"),
        rule(r"雨", "🌧️", 6.0, "sad"),
        rule(r"闇|黒|影", "🌑", 6.0, "dark"),
        rule(r"夜", "🌃", 5.0, "dark"),
        rule(r"月", "🌙", 6.0, "dreamy"),
        rule(r"星|光", "✨", 6.0, "dreamy"),
        rule(r"空|雲|風", "☁️", 5.0, "dreamy"),
        rule(r"海|波", "🌊", 6.0, "dreamy"),
        rule(r"夢", "💫", 6.0, "dreamy"),
        rule(r"桜|花", "🌸", 6.0, "romantic"),
        rule(r"炎|火|燃", "🔥", 6.0, "hype"),
        rule(r"雪|冬", "❄️", 6.0, "dreamy"),
        // Korean
        rule(r"사랑|마음|심장", "❤️", 6.0, "romantic"),
        rule(r"눈물|슬픔|아픔", "😢", 6.0, "sad"),
        rule(r"밤|새벽", "🌃", 5.0, "dark"),
        rule(r"달", "🌙", 6.0, "dreamy"),
        rule(r"별|빛", "✨", 6.0, "dreamy"),
        rule(r"하늘|구름|바람", "☁️", 5.0, "dreamy"),
        rule(r"바다|파도", "🌊", 6.0, "dreamy"),
        rule(r"꿈", "💫", 6.0, "dreamy"),
        rule(r"꽃", "🌸", 6.0, "romantic"),
        rule(r"불|타올라", "🔥", 6.0, "hype"),
    ]
});

static ARTIST_MOOD_HINTS: LazyLock<Vec<ArtistHint>> = LazyLock::new(|| {
    vec![
        ArtistHint {
            regex: Regex::new(r"(?i)\b(?:the weeknd|chase atlantic|brent faiyaz|partynextdoor|6lack|sza|doja cat|billie eilish|lana del rey|the neighbourhood|arctic monkeys|cig(?:arettes)? after sex|justine skye|bryson tiller|don toliver)\b").unwrap(),
            mood: "dark",
            weight: 8.0,
        },
        ArtistHint {
            regex: Regex::new(r"(?i)\b(?:joji|keshi|niki|olivia rodrigo|adele|sam smith|conan gray|giveon|frank ocean|dean|heize|bowkylion|three man down|cocktail|potato|polycat)\b").unwrap(),
            mood: "sad",
            weight: 7.0,
        },
        ArtistHint {
            regex: Regex::new(r"(?i)\b(?:travis scott|playboi carti|kendrick|drake|future|metro boomin|kanye|ye|21 savage|central cee|bad bunny|blackpink|stray kids|aespa|lisa|jennie|youngohm|urboytj)\b").unwrap(),
            mood: "hype",
            weight: 8.0,
        },
        ArtistHint {
            regex: Regex::new(r"(?i)\b(?:newjeans|laufey|clairo|beabadoobee|wave to earth|hybs|dept|scrubb|whal & dolph|ink waruntorn|taylor swift|ariana grande|sabrina carpenter)\b").unwrap(),
            mood: "romantic",
            weight: 7.0,
        },
        ArtistHint {
            regex: Regex::new(r"(?i)\b(?:daft punk|tame impala|porter robinson|m83|beach house|yoasobi|radwimps|fujii kaze|vaundy|ado|eve)\b").unwrap(),
            mood: "dreamy",
            weight: 7.0,
        },
    ]
});

static WORD_SEGMENTER: LazyLock<WordSegmenterBorrowed<'static>> =
    LazyLock::new(|| WordSegmenter::new_auto(WordBreakInvariantOptions::default()));

fn is_thai_char(c: char) -> bool {
    ('\u{0E00}'..='\u{0E7F}').contains(&c)
}

fn starts_with_emoji(text: &str) -> bool {
    let Some(first) = text.trim_start().chars().next() else {
        return false;
    };
    let cp = first as u32;
    matches!(
        cp,
        0x2300..=0x23FF
            | 0x2600..=0x27BF
            | 0x2B00..=0x2BFF
            | 0x1F000..=0x1FAFF
    )
}

/// Insert invisible Zero-Width Spaces (\u{200B}) at Thai word boundaries so Discord's
/// status bubble wraps Thai sentences smoothly beside the emoji.
pub fn format_thai_wrap(text: &str) -> String {
    if text.is_empty() || !text.chars().any(is_thai_char) {
        return text.to_string();
    }

    let boundaries: Vec<usize> = WORD_SEGMENTER.segment_str(text).collect();
    if boundaries.len() <= 2 {
        return text.to_string();
    }

    let mut segments: Vec<&str> = Vec::with_capacity(boundaries.len().saturating_sub(1));
    for win in boundaries.windows(2) {
        segments.push(&text[win[0]..win[1]]);
    }
    if segments.len() <= 1 {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len() + segments.len() * 3);
    out.push_str(segments[0]);
    for i in 1..segments.len() {
        let prev = segments[i - 1];
        let curr = segments[i];
        let prev_thai = prev.chars().next_back().is_some_and(is_thai_char);
        let curr_thai = curr.chars().next().is_some_and(is_thai_char);
        if prev_thai && curr_thai {
            out.push('\u{200B}');
        }
        out.push_str(curr);
    }

    if out.encode_utf16().count() <= 116 {
        out
    } else {
        text.to_string()
    }
}

fn hash_string(s: &str) -> usize {
    let mut hash: i32 = 0;
    for ch in s.encode_utf16() {
        hash = hash.wrapping_shl(5).wrapping_sub(hash).wrapping_add(ch as i32);
    }
    hash.unsigned_abs() as usize
}

fn score_line(text: &str) -> (HashMap<&'static str, f64>, HashMap<&'static str, f64>) {
    let mut emoji_scores: HashMap<&'static str, f64> = HashMap::new();
    let mut mood_scores: HashMap<&'static str, f64> = HashMap::from([
        ("dark", 0.0),
        ("sad", 0.0),
        ("romantic", 0.0),
        ("hype", 0.0),
        ("dreamy", 0.0),
        ("chill", 0.0),
    ]);

    let mut add = |emoji: &'static str, weight: f64, mood: &'static str| {
        *emoji_scores.entry(emoji).or_insert(0.0) += weight;
        if let Some(m) = mood_scores.get_mut(mood) {
            *m += weight;
        }
    };

    for r in PHRASE_RULES.iter() {
        if r.regex.is_match(text) {
            add(r.emoji, r.weight, r.mood);
        }
    }
    for r in EN_WORD_RULES.iter() {
        if r.regex.is_match(text) {
            add(r.emoji, r.weight, r.mood);
        }
    }
    for r in NON_LATIN_RULES.iter() {
        if r.regex.is_match(text) {
            add(r.emoji, r.weight, r.mood);
        }
    }

    (emoji_scores, mood_scores)
}

pub struct EmojiEngine {
    current_mood: &'static str,
    line_cache: HashMap<String, &'static str>,
    cache_order: VecDeque<String>,
    last_picked: Option<&'static str>,
}

impl Default for EmojiEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl EmojiEngine {
    pub fn new() -> Self {
        Self {
            current_mood: "chill",
            line_cache: HashMap::new(),
            cache_order: VecDeque::new(),
            last_picked: None,
        }
    }

    pub fn mood_info(&self) -> MoodInfo {
        MoodInfo {
            mood: self.current_mood,
            badge: mood_badge(self.current_mood),
        }
    }

    pub fn analyze_song_mood(&mut self, lyrics: &[LyricLine], title: &str, artist: &str) -> MoodInfo {
        self.line_cache.clear();
        self.cache_order.clear();
        self.last_picked = None;

        let mut totals: HashMap<&'static str, f64> = HashMap::from([
            ("dark", 0.0),
            ("sad", 0.0),
            ("romantic", 0.0),
            ("hype", 0.0),
            ("dreamy", 0.0),
            ("chill", 0.0),
        ]);

        let meta_text = format!("{title} {artist}");
        let meta_trimmed = meta_text.trim();
        if !meta_trimmed.is_empty() {
            for hint in ARTIST_MOOD_HINTS.iter() {
                if hint.regex.is_match(meta_trimmed) {
                    *totals.entry(hint.mood).or_insert(0.0) += hint.weight;
                }
            }
            let (_, meta_moods) = score_line(meta_trimmed);
            for (m, v) in meta_moods {
                *totals.entry(m).or_insert(0.0) += v * 1.5;
            }
        }

        for item in lyrics {
            if item.text.is_empty() {
                continue;
            }
            let (_, line_moods) = score_line(&item.text);
            for (m, v) in line_moods {
                *totals.entry(m).or_insert(0.0) += v;
            }
        }

        let mut best_mood: &'static str = "chill";
        let mut best_score = 0.0;
        for mood in ["dark", "sad", "romantic", "hype", "dreamy"] {
            let score = *totals.get(mood).unwrap_or(&0.0);
            if score > best_score {
                best_score = score;
                best_mood = mood;
            }
        }

        if best_score < 6.0 {
            best_mood = "chill";
        }
        self.current_mood = best_mood;
        self.mood_info()
    }

    pub fn pick_emoji(&mut self, raw_text: &str, extra_text: &str, line_key: Option<&str>) -> &'static str {
        let cache_key = match line_key {
            Some(k) => k.to_string(),
            None => format!("{raw_text}|||{extra_text}"),
        };
        if let Some(&cached) = self.line_cache.get(&cache_key) {
            return cached;
        }

        let combined = format!("{raw_text} {extra_text}");
        let combined = combined.trim();
        let (emoji_scores, _) = score_line(combined);
        let palette = mood_palette(self.current_mood);

        let chosen: &'static str = if !emoji_scores.is_empty() {
            let mut ranked: Vec<(&'static str, f64)> = emoji_scores.into_iter().collect();
            ranked.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        let a_in = usize::from(palette.contains(&a.0));
                        let b_in = usize::from(palette.contains(&b.0));
                        b_in.cmp(&a_in)
                    })
                    .then_with(|| a.0.cmp(b.0))
            });

            if ranked.len() > 1
                && self.last_picked == Some(ranked[0].0)
                && ranked[1].1 >= ranked[0].1 * 0.75
            {
                ranked[1].0
            } else {
                ranked[0].0
            }
        } else {
            let idx = hash_string(if combined.is_empty() { "♪" } else { combined }) % palette.len();
            let candidate = palette[idx];
            if self.last_picked == Some(candidate) && palette.len() > 1 {
                palette[(idx + 1) % palette.len()]
            } else {
                candidate
            }
        };

        self.last_picked = Some(chosen);
        self.line_cache.insert(cache_key.clone(), chosen);
        self.cache_order.push_back(cache_key);
        if self.line_cache.len() > 400
            && let Some(oldest) = self.cache_order.pop_front()
        {
            self.line_cache.remove(&oldest);
        }

        chosen
    }

    pub fn attach_emoji(
        &mut self,
        display_text: &str,
        raw_text: &str,
        extra_text: &str,
        line_key: Option<&str>,
    ) -> String {
        if display_text.is_empty() || starts_with_emoji(display_text) {
            return display_text.to_string();
        }
        let emoji = self.pick_emoji(raw_text, extra_text, line_key);
        let formatted = format_thai_wrap(display_text);
        format!("{emoji}\u{00A0}{formatted}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_negation_beats_love() {
        let mut engine = EmojiEngine::new();
        assert_eq!(engine.pick_emoji("I don't love you anymore", "", None), "💔");
        assert_eq!(engine.pick_emoji("ฉันไม่รักเธอแล้ว", "", None), "💔");
    }

    #[test]
    fn test_word_boundaries_prevent_false_positives() {
        let mut engine = EmojiEngine::new();
        // "little" must NOT match "lit" (⚡), "start" must NOT match "star" (🌌)
        let e1 = engine.pick_emoji("just a little start", "", None);
        assert_ne!(e1, "⚡");
        assert_ne!(e1, "🌌");
    }

    #[test]
    fn test_song_mood_analysis() {
        let mut engine = EmojiEngine::new();
        let lyrics = vec![
            LyricLine { time: 0.0, text: "After hours in the dark".into() },
            LyricLine { time: 3000.0, text: "Red wine and shadows at midnight".into() },
        ];
        let mood = engine.analyze_song_mood(&lyrics, "After Hours", "The Weeknd");
        assert_eq!(mood.mood, "dark");
        assert_eq!(mood.badge, "DARK 🌑");
    }

    #[test]
    fn test_thai_zwsp_wrap() {
        let wrapped = format_thai_wrap("ฉันคิดถึงเธอมากที่สุดเลย");
        assert!(wrapped.contains('\u{200B}'));
        assert_eq!(wrapped.replace('\u{200B}', ""), "ฉันคิดถึงเธอมากที่สุดเลย");
    }

    #[test]
    fn test_attach_emoji_no_double_and_nbsp() {
        let mut engine = EmojiEngine::new();
        let out = engine.attach_emoji("I love you", "I love you", "", Some("0:I love you"));
        assert!(out.starts_with("❤️\u{00A0}"));
        let already = engine.attach_emoji("🔥 already styled", "already styled", "", None);
        assert_eq!(already, "🔥 already styled");
    }
}
