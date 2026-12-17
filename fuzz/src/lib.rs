//! Shared input shapes for the fuzz targets.

/// Splits a config-writer input into the keys to set and the file's text.
///
/// The input is `KEY=VALUE` lines, a NUL byte, then the file (no NUL: all of it is the
/// file, and nothing is set). Keys and values are kept to what recipes and eggs really
/// write (every egg in the library): keys are letters, digits and `-._/[]*` (brackets
/// in pairs), and values are one line, without control characters or spaces at the
/// ends. Each key appears once (rules are a map), and no two contradict each other.
pub fn config_input(data: &[u8]) -> Option<(Vec<(String, String)>, &str)> {
    let text = std::str::from_utf8(data).ok()?;
    let (rules, file) = match text.split_once('\0') {
        Some((rules, file)) => (rules, file),
        None => ("", text),
    };
    // Lines end in `\n` or `\r\n`; a lone `\r` (classic Mac OS) isn't a line ending
    // any of the editors know.
    if file.replace("\r\n", "").contains('\r') {
        return None;
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (k, v) in rules
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(k, v)| {
            !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-._/[]*".contains(c))
                && k.matches('[').count() == k.matches(']').count()
                && !v.chars().any(char::is_control)
                && v.trim() == *v
        })
        .take(16)
    {
        // Rules that name the same thing (`[S].k` and `S.k`), or where one sets a value
        // and another something inside it (`a.b` and `a.b.c`), contradict each other;
        // no recipe or egg has them.
        let clashes = |key: &str| {
            let (a, b) = (same_key(key), same_key(k));
            a == b || a.starts_with(&format!("{b}.")) || b.starts_with(&format!("{a}."))
        };
        if !pairs.iter().any(|(key, _)| clashes(key)) {
            pairs.push((k.to_string(), v.to_string()));
        }
    }
    Some((pairs, file))
}

/// A rule's key without brackets or empty parts: `[S].k`, `S.k` and `.S..k` are the same.
fn same_key(key: &str) -> String {
    key.split(['.', '[', ']', '/'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(".")
}

/// Runs an editor twice: it must not panic, and setting the same keys on its own
/// output must change nothing (Raptr runs it before every start and only writes the
/// file when it changed).
pub fn check_idempotent(
    data: &[u8],
    edit: impl Fn(&str, &[(&str, String)]) -> Result<String, String>,
) {
    let Some((pairs, file)) = config_input(data) else {
        return;
    };
    let pairs: Vec<(&str, String)> = pairs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let Ok(once) = edit(file, &pairs) else { return };
    let twice = edit(&once, &pairs).expect("the editor's own output parses");
    assert_eq!(once, twice, "setting the same keys again changed the file");
}

/// Uses a recipe the way creating and starting a server does, with its default values:
/// none of it may panic, whatever the recipe says.
pub fn exercise_recipe(recipe: &raptr_core::Recipe) {
    use raptr_core::catalog::recipe::TemplateContext;

    let defaults = recipe.default_values();
    let values = recipe.check_values(&defaults).unwrap_or(defaults);
    let _ = recipe.ports(&values);
    let _ = recipe.main_port(&values);
    let _ = recipe.ready_fallback();
    let _ = recipe.is_done_line("Done (1.234s)! For help, type \"help\"");
    let _ = recipe.docker_image(&values, Some(21));
    for v in &recipe.variables {
        let _ = v.check(&v.default);
        let _ = v.check("25565");
    }
    // A database's values, so `{{db.<label>.<key>}}` placeholders are exercised too.
    let db: std::collections::BTreeMap<String, String> = [
        ("db.main.host", "127.0.0.1"),
        ("db.main.port", "3306"),
        ("db.main.user", "raptr"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let ctx = TemplateContext {
        values: &values,
        java: Some("java"),
        java_major: Some(21),
        jvm_flags: &[],
        args_file: None,
        server_dir: Some("/home/container".into()),
        db: Some(&db),
    };
    let _ = ctx.argv(&recipe.startup.command);
    for file in &recipe.config_files {
        for value in file.set.values() {
            let _ = ctx.render(value);
        }
    }
}
