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
