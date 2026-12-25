//! What's in `.tmpl` files: `${NAME}` is filled in from the server's values, `${NAME:-default}`
//! falls back to a default (when it's unset or empty), and `$${` writes a literal `${`. A linked database's
//! details are `{{db.luckperms.host}}` (as in eggs' config files), the same as
//! `${db.luckperms.host}`. Nothing else: no conditionals, no loops. A name that isn't
//! like `DB_PASSWORD` (letters, digits, `_`, dots for `servers.survival.port`) is left
//! as it is, so files that use `${…}` or `{{…}}` for their own purposes come through
//! untouched.

/// Fills `text` in. Every name with no value and no default is returned instead, so
/// one start reports them all.
pub fn render(text: &str, value: impl Fn(&str) -> Option<String>) -> Result<String, Vec<String>> {
    let mut out = String::with_capacity(text.len());
    let mut missing: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['$', '{']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if let Some(after_brace) = tail.strip_prefix('{') {
            // `{{db.<label>.<key>}}`; any other `{` is the file's own.
            match db_placeholder(tail) {
                Some((name, len)) => {
                    match value(name).filter(|v| !v.is_empty()) {
                        Some(v) => out.push_str(&v),
                        None => {
                            if !missing.iter().any(|m| m == name) {
                                missing.push(name.to_string());
                            }
                        }
                    }
                    rest = &tail[len..];
                }
                None => {
                    out.push('{');
                    rest = after_brace;
                }
            }
            continue;
        }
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
            // An empty value takes the default when there is one; otherwise it's
            // empty (an optional secret left unset).
            match value(name)
                .filter(|v| !v.is_empty() || default.is_none())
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

/// `{{db.luckperms.host}}` (spaces inside allowed) at the start of `text`: the name and
/// how long the placeholder is.
fn db_placeholder(text: &str) -> Option<(&str, usize)> {
    let body = text.strip_prefix("{{")?;
    let end = body.find("}}")?;
    let name = body[..end].trim();
    let parts: Vec<&str> = name.split('.').collect();
    let ok = parts.len() == 3 && parts[0] == "db" && is_placeholder(name);
    ok.then_some((name, 2 + end + 2))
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
            ["A", "B"]
        );
    }

    #[test]
    fn an_empty_value_is_empty_unless_there_is_a_default() {
        // An optional secret left unset.
        assert_eq!(
            render("a=${EMPTY};b=${EMPTY:-x}", values).unwrap(),
            "a=;b=x"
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
    fn fills_in_databases() {
        let values = |name: &str| match name {
            "db.luckperms.password" => Some("pw".to_string()),
            "db.luckperms.host" => Some("127.0.0.1".to_string()),
            _ => None,
        };
        assert_eq!(
            render(
                "address: '{{db.luckperms.host}}'\npassword: '{{ db.luckperms.password }}'\nsame: ${db.luckperms.host}\nown: {{player}} {x}\n",
                values
            )
            .unwrap(),
            "address: '127.0.0.1'\npassword: 'pw'\nsame: 127.0.0.1\nown: {{player}} {x}\n"
        );
        assert_eq!(
            render("{{db.lp.password}} {{db.lp.password}}", values).unwrap_err(),
            ["db.lp.password"]
        );
        assert_eq!(names("{{db.lp.url}} ${A}"), ["db.lp.url", "A"]);
    }

    #[test]
    fn lists_names() {
        assert_eq!(names("${A} ${B:-x} ${A}"), ["A", "B"]);
    }
}
