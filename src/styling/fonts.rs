const NORMAL_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

fn font_table(style: &str) -> Option<&'static str> {
    match style {
        "soft_italic" => Some("𝑎𝑏𝑐𝑑𝑒𝑓𝑔ℎ𝑖𝑗𝑘𝑙𝑚𝑛𝑜𝑝𝑞𝑟𝑠𝑡𝑢𝑣𝑤𝑥𝑦𝑧𝑎𝑏𝑐𝑑𝑒𝑓𝑔ℎ𝑖𝑗𝑘𝑙𝑚𝑛𝑜𝑝𝑞𝑟𝑠𝑡𝑢𝑣𝑤𝑥𝑦𝑧0123456789"),
        "bold" => Some("𝗔𝗕𝗖𝗗𝗘𝗙𝗚𝗛𝗜𝗝𝗞𝗟𝗠𝗡𝗢𝗣𝗤𝗥𝗦𝗧𝗨𝗩𝗪𝗫𝗬𝗭𝗮𝗯𝗰𝗱𝗲𝗳𝗴𝗵𝗶𝗷𝗸𝗹𝗺𝗻𝗼𝗽𝗾𝗿𝘀𝘁𝘂𝘃𝘄𝘅𝘆𝘇𝟬𝟭𝟮𝟯𝟰𝟱𝟲𝟳𝟴𝟵"),
        "italic" => Some("𝘈𝘉𝘊𝘋𝘌𝘍𝘎𝘏𝘐𝘑𝘒𝘓𝘔𝘕𝘖𝘗𝘘𝘙𝘚𝘛𝘜𝘝𝘞𝘟𝘠𝘡𝘢𝘣𝘤𝘥𝘦𝘧𝘨𝘩𝘪𝘫𝘬𝘭𝘮𝘯𝘰𝘱𝘲𝘳𝘴𝘵𝘶𝘷𝘸𝘹𝘺𝘻0123456789"),
        "bold_italic" => Some("𝘼𝘽𝘾𝘿𝙀𝙁𝙂𝙃𝙄𝙅𝙆𝙇𝙈𝙉𝙊𝙋𝙌𝙍𝙎𝙏𝙐𝙑𝙒𝙓𝙔𝙕𝙖𝙗𝙘𝙙𝙚𝙛𝙜𝙝𝙞𝙟𝙠𝙡𝙢𝙣𝙤𝙥𝙦𝙧𝙨𝙩𝙪𝙫𝙬𝙭𝙮𝙯0123456789"),
        "monospace" => Some("𝙰𝙱𝙲𝙳𝙴𝙵𝙶𝙷𝙸𝙹𝙺𝙻𝙼𝙽𝙾𝙿𝚀𝚁𝚂𝚃𝚄𝚅𝚆𝚇𝚈𝚉𝚊𝚋𝚌𝚍𝚎𝚏𝚐𝚑𝚒𝚓𝚔𝚕𝚖𝚗𝚘𝚙𝚚𝚛𝚜𝚝𝚞𝚟𝚠𝚡𝚢𝚣𝟶𝟷𝟸𝟹𝟺𝟻𝟼𝟽𝟾𝟿"),
        "script" => Some("𝒜ℬ𝒞𝒟ℰℱ𝒢ℋℐ𝒥𝒦ℒℳ𝒩𝒪𝒫𝒬ℛ𝒮𝒯𝒰𝒱𝒲𝒳𝒴𝒵𝒶𝒷𝒸𝒹ℯ𝒻ℊ𝒽𝒾𝒿𝓀𝓁𝓂𝓃ℴ𝓅𝓆𝓇𝓈𝓉𝓊𝓋𝓌𝓍𝓎𝓏0123456789"),
        "gothic" => Some("𝔄𝔅ℭ𝔇𝔈𝔉𝔊ℌℑ𝔍𝔎𝔏𝔐𝔑𝔒𝔓𝔔ℜ𝔖𝔗𝔘𝔙𝔚𝔛𝔜ℨ𝔞𝔟𝔠𝔡𝔢𝔣𝔤𝔥𝔦𝔧𝔨𝔩𝔪𝔫𝔬𝔭𝔮𝔯𝔰𝔱𝔲𝔳𝔴𝔵𝔶𝔷0123456789"),
        "doublestruck" => Some("𝔸𝔹ℂ𝔻𝔼𝔽𝔾ℍ𝕀𝕁𝕂𝕃𝕄ℕ𝕆ℙℚℝ𝕊𝕋𝕌𝕍𝕎𝕏𝕐ℤ𝕒𝕓𝕔𝕕𝕖𝕗𝕘𝕙𝕚𝕛𝕜𝕝𝕞𝕟𝕠𝕡𝕢𝕣𝕤𝕥𝕦𝕧𝕨𝕩𝕪𝕫𝟘𝟙𝟚𝟛𝟜𝟝𝟞𝟟𝟠𝟡"),
        "smallcaps" => Some("ᴀʙᴄᴅᴇғɢʜɪᴊᴋʟᴍɴᴏᴘǫʀsᴛᴜᴠᴡxʏᴢᴀʙᴄᴅᴇғɢʜɪᴊᴋʟᴍɴᴏᴘǫʀsᴛᴜᴠᴡxʏᴢ0123456789"),
        _ => None,
    }
}

pub fn apply_font(text: &str, style: &str) -> String {
    if text.is_empty() || style == "normal" {
        return text.to_string();
    }
    let Some(table) = font_table(style) else {
        return text.to_string();
    };
    let mapped: Vec<char> = table.chars().collect();
    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        if let Some(idx) = NORMAL_CHARS.find(ch)
            && let Some(&replacement) = mapped.get(idx)
        {
            out.push(replacement);
            continue;
        }
        out.push(ch);
    }
    out
}

/// Safely truncate a string to at most `max_chars` Unicode scalar values (never splits UTF-8/emoji).
/// Also guards against exceeding Discord's 128 UTF-16 code unit limit when `max_chars == 128`.
pub fn safe_slice_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut utf16_count = 0usize;

    for (char_count, ch) in text.chars().enumerate() {
        let u16_len = ch.len_utf16();
        if char_count + 1 > max_chars || utf16_count + u16_len > max_chars {
            break;
        }
        out.push(ch);
        utf16_count += u16_len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_fonts() {
        assert_eq!(apply_font("Hello 123", "normal"), "Hello 123");
        assert_eq!(apply_font("Hello", "soft_italic"), "ℎ𝑒𝑙𝑙𝑜");
        assert_eq!(apply_font("Ab1", "bold"), "𝗔𝗯𝟭");
        assert_eq!(apply_font("Hi ไทย!", "monospace"), "𝙷𝚒 ไทย!");
        assert_eq!(apply_font("xyz", "smallcaps"), "xʏᴢ");
        assert_eq!(apply_font("Test", "unknown_style"), "Test");
    }

    #[test]
    fn test_safe_slice_respects_utf16_and_emoji() {
        let repeated = "🔥".repeat(80); // 160 UTF-16 code units
        let sliced = safe_slice_chars(&repeated, 128);
        assert!(sliced.encode_utf16().count() <= 128);
        assert_eq!(sliced.chars().count(), 64);

        let thai = "สวัสดีชาวโลก";
        assert_eq!(safe_slice_chars(thai, 6), "สวัสดี");
    }
}
