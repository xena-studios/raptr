//! `.tmpl` files: `${NAME}` is filled in from the server's values, `${NAME:-default}`
//! falls back to a default, and `$${` writes a literal `${`. Nothing else: no
//! conditionals, no loops. A name that isn't like `DB_PASSWORD` (letters, digits, `_`,
//! dots for `servers.survival.port`) is left as it is, so files that use `${…}` for
//! their own purposes come through untouched.

/// Fills `text` in. Every name with no value and no default is returned instead, so
/// one start reports them all.
pub fn render(text: &str, value: impl Fn(&str) -> Option<String>) -> Result<String, Vec<String>> {
    let mut out = String::with_capacity(text.len());
    let mut missing: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if let Some(after) = tail.strip_prefix("$${") {
            out.push_str("${");
            rest = after;
            continue;
        }
        let Some(body_start) = tail.strip_prefix("${") else {
            out.push('$');
            rest = &tail[1..];
            continue;
        };
        let Some(close) = body_start.find('}') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let body = &body_start[..close];
        let (name, default) = match body.split_once(":-") {
            Some((n, d)) => (n, Some(d)),
            None => (body, None),
        };
        if !is_placeholder(name) {
            out.push_str(&tail[..2 + close + 1]);
        } else {
            match value(name)
                .filter(|v| !v.is_empty())
                .or(default.map(str::to_string))
            {
                Some(v) => out.push_str(&v),
                None => {
                    if !missing.iter().any(|m| m == name) {
                        missing.push(name.to_string());
                    }
                }
            }
        }
        rest = &body_start[close + 1..];
    }
    out.push_str(rest);
    if missing.is_empty() {
        Ok(out)
    } else {
        Err(missing)
    }
}

/// The names a template uses, for "this needs DB_PASSWORD".
pub fn names(text: &str) -> Vec<String> {
    let out = std::cell::RefCell::new(Vec::<String>::new());
    let _ = render(text, |name| {
        let mut out = out.borrow_mut();
        if !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
        Some(String::from("x"))
    });
    out.into_inner()
}

fn is_placeholder(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(name: &str) -> Option<String> {
        match name {
            "DB_PASSWORD" => Some("hunter2".into()),
            "servers.survival.port" => Some("25566".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn fills_in_names_and_defaults() {
        let text = "password: '${DB_PASSWORD}'\nsurvival = \"127.0.0.1:${servers.survival.port}\"\nstorage: ${STORAGE:-h2}\n";
        assert_eq!(
            render(text, values).unwrap(),
            "password: 'hunter2'\nsurvival = \"127.0.0.1:25566\"\nstorage: h2\n"
        );
    }

    #[test]
    fn reports_every_missing_name_once() {
        assert_eq!(
            render("${A} ${B} ${A} ${EMPTY}", values).unwrap_err(),
            ["A", "B", "EMPTY"]
        );
    }

    #[test]
    fn leaves_other_dollars_alone() {
        let text = "cost: $5\nliteral: $${HOME}\nlower: ${not a name}\nopen: ${X";
        assert_eq!(
            render(text, values).unwrap(),
            "cost: $5\nliteral: ${HOME}\nlower: ${not a name}\nopen: ${X"
        );
    }

    #[test]
    fn lists_names() {
        assert_eq!(names("${A} ${B:-x} ${A}"), ["A", "B"]);
    }
}
