//! MOTD text: the plain text of chat components, `§` formatting codes, and styled
//! runs for the server-list preview.
/// The plain text of a chat component ("text" plus "extra"), or a plain string.
pub fn component_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Object(map) => {
            let mut out = map
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or_default()
                .to_string();
            if let Some(serde_json::Value::Array(extra)) = map.get("extra") {
                for part in extra {
                    out.push_str(&component_text(part));
                }
            }
            out
        }
        serde_json::Value::Array(parts) => parts.iter().map(component_text).collect(),
        _ => String::new(),
    }
}

/// A chat component as text with `§` codes, the way older clients and the server list
/// show it: colours and styles (inherited from parent components) become codes; text
/// that already has codes keeps them.
pub fn component_codes(value: &serde_json::Value) -> String {
    let mut out = String::new();
    let mut last = Style::default();
    walk_codes(value, &Style::default(), &mut last, &mut out);
    out
}

/// A component's style, as legacy codes.
#[derive(Debug, Clone, Default, PartialEq)]
struct Style {
    color: Option<char>,
    bold: bool,
    italic: bool,
    underlined: bool,
    strikethrough: bool,
    obfuscated: bool,
}

impl Style {
    fn codes(&self) -> String {
        let mut out = String::new();
        out.push('§');
        out.push(self.color.unwrap_or('r'));
        for (on, code) in [
            (self.obfuscated, 'k'),
            (self.bold, 'l'),
            (self.strikethrough, 'm'),
            (self.underlined, 'n'),
            (self.italic, 'o'),
        ] {
            if on {
                out.push('§');
                out.push(code);
            }
        }
        out
    }
}

const COLORS: [(&str, char, u32); 16] = [
    ("black", '0', 0x000000),
    ("dark_blue", '1', 0x0000AA),
    ("dark_green", '2', 0x00AA00),
    ("dark_aqua", '3', 0x00AAAA),
    ("dark_red", '4', 0xAA0000),
    ("dark_purple", '5', 0xAA00AA),
    ("gold", '6', 0xFFAA00),
    ("gray", '7', 0xAAAAAA),
    ("dark_gray", '8', 0x555555),
    ("blue", '9', 0x5555FF),
    ("green", 'a', 0x55FF55),
    ("aqua", 'b', 0x55FFFF),
    ("red", 'c', 0xFF5555),
    ("light_purple", 'd', 0xFF55FF),
    ("yellow", 'e', 0xFFFF55),
    ("white", 'f', 0xFFFFFF),
];

/// A colour name or `#rrggbb` as the nearest of the 16 colour codes.
fn color_code(name: &str) -> Option<char> {
    if let Some(hex) = name.strip_prefix('#') {
        let rgb = u32::from_str_radix(hex, 16)
            .ok()
            .filter(|_| hex.len() == 6)?;
        let channel = |v: u32, shift: u32| ((v >> shift) & 0xFF) as i64;
        return COLORS
            .iter()
            .min_by_key(|(_, _, c)| {
                [16, 8, 0]
                    .iter()
                    .map(|s| (channel(rgb, *s) - channel(*c, *s)).pow(2))
                    .sum::<i64>()
            })
            .map(|(_, code, _)| *code);
    }
    COLORS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, code, _)| *code)
}

fn walk_codes(value: &serde_json::Value, parent: &Style, last: &mut Style, out: &mut String) {
    fn emit(text: &str, style: &Style, last: &mut Style, out: &mut String) {
        if text.is_empty() {
            return;
        }
        if style != last {
            out.push_str(&style.codes());
            *last = style.clone();
        }
        out.push_str(text);
    }
    match value {
        serde_json::Value::String(s) => emit(s, parent, last, out),
        serde_json::Value::Array(parts) => {
            for part in parts {
                walk_codes(part, parent, last, out);
            }
        }
        serde_json::Value::Object(map) => {
            let flag = |key: &str, inherited: bool| {
                map.get(key).and_then(|v| v.as_bool()).unwrap_or(inherited)
            };
            let style = Style {
                color: map
                    .get("color")
                    .and_then(|c| c.as_str())
                    .map_or(parent.color, |c| color_code(c).or(parent.color)),
                bold: flag("bold", parent.bold),
                italic: flag("italic", parent.italic),
                underlined: flag("underlined", parent.underlined),
                strikethrough: flag("strikethrough", parent.strikethrough),
                obfuscated: flag("obfuscated", parent.obfuscated),
            };
            if let Some(text) = map.get("text").and_then(|t| t.as_str()) {
                emit(text, &style, last, out);
            }
            if let Some(serde_json::Value::Array(extra)) = map.get("extra") {
                for part in extra {
                    walk_codes(part, &style, last, out);
                }
            }
        }
        _ => {}
    }
}

/// Removes `§` formatting codes.
pub fn strip_codes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// One run of MOTD text with its colour and style, for the preview.
#[derive(Debug, Clone, PartialEq)]
pub struct Styled {
    pub text: String,
    /// RGB, from Minecraft's 16 colour codes; white by default.
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
}

/// Splits `§`-coded MOTD text into styled runs (lines split on `\n`).
pub fn styled_lines(text: &str) -> Vec<Vec<Styled>> {
    const COLORS: [u32; 16] = [
        0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555,
        0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF,
    ];
    let text = text.replace("\\n", "\n");
    text.split('\n')
        .take(2)
        .map(|line| {
            let mut runs = Vec::new();
            let mut current = Styled {
                text: String::new(),
                color: 0xAAAAAA,
                bold: false,
                italic: false,
            };
            let mut chars = line.chars();
            while let Some(c) = chars.next() {
                if c == '§' || c == '&' {
                    let Some(code) = chars.next() else { break };
                    let code = code.to_ascii_lowercase();
                    if !current.text.is_empty() {
                        runs.push(current.clone());
                        current.text.clear();
                    }
                    match code {
                        '0'..='9' | 'a'..='f' => {
                            current.color = COLORS[code.to_digit(16).unwrap_or(15) as usize];
                            current.bold = false;
                            current.italic = false;
                        }
                        'l' => current.bold = true,
                        'o' => current.italic = true,
                        'r' => {
                            current = Styled {
                                text: String::new(),
                                color: 0xAAAAAA,
                                bold: false,
                                italic: false,
                            }
                        }
                        _ => {}
                    }
                } else {
                    current.text.push(c);
                }
            }
            if !current.text.is_empty() {
                runs.push(current);
            }
            runs
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_become_section_codes() {
        let plain = serde_json::json!("§aHello §lthere");
        assert_eq!(component_codes(&plain), "§aHello §lthere");
        let component = serde_json::json!({
            "text": "A ",
            "extra": [
                {"text": "green", "color": "green", "bold": true},
                {"text": " plain"},
                {"text": "!", "color": "#FF0000"}
            ]
        });
        assert_eq!(component_codes(&component), "A §a§lgreen§r plain§4!");
        // Children inherit their parent's style.
        let nested = serde_json::json!({"text": "", "color": "gold", "extra": ["x", {"text": "y", "italic": true}]});
        assert_eq!(component_codes(&nested), "§6x§6§oy");
        assert_eq!(strip_codes(&component_codes(&component)), "A green plain!");
    }
    #[test]
    fn motd_text_and_styles() {
        let v: serde_json::Value =
            serde_json::json!({"text": "A ", "extra": [{"text": "§aServer"}]});
        assert_eq!(strip_codes(&component_text(&v)), "A Server");
        let lines = styled_lines("§cRed §lBold\\n&7second");
        assert_eq!(lines.len(), 2);
        assert_eq!(
            lines[0][0],
            Styled {
                text: "Red ".into(),
                color: 0xFF5555,
                bold: false,
                italic: false
            }
        );
        assert!(lines[0][1].bold);
        assert_eq!(lines[1][0].color, 0xAAAAAA);
    }
}
