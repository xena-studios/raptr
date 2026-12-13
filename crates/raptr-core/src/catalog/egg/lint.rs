//! What's wrong with an egg beyond its shape: both of its sides compile, its start
//! commands only use values it has, its images are real image names, its ports don't
//! clash, and a native start command never hands values to a shell. `raptr egg check`
//! and the library test both use it.

use std::sync::OnceLock;

use serde_json::Value;

use super::{Egg, LibraryHints};
use crate::catalog::recipe::{Protocol, Recipe};

/// Values a container's `STARTUP` can use besides the egg's variables: what Raptr and
/// the image put in the environment.
const CONTAINER_VALUES: &[&str] = &[
    "SERVER_MEMORY",
    "SERVER_PORT",
    "SERVER_IP",
    "HOME",
    "TZ",
    "STARTUP",
];

/// Values a native start command can use besides the variables.
const NATIVE_VALUES: &[&str] = &["java", "jvm_flags", "java_major", "args_file", "server_dir"];

/// Every problem with `egg`, each a sentence; empty when it's fine. `library` is what
/// the library knows about it, for an egg from the library.
pub fn problems(egg: &Egg, install: Option<&str>, library: Option<LibraryHints>) -> Vec<String> {
    let mut out = Vec::new();
    if egg.docker_images.is_empty() && egg.native.is_none() {
        out.push("it has neither docker_images nor native:, so nothing can run it".into());
    }
    for (label, image) in &egg.docker_images {
        if !is_image_ref(image) {
            out.push(format!(
                "docker_images.{label}: {image:?} isn't an image name"
            ));
        }
    }
    if let Some(i) = &egg.scripts.installation
        && !is_image_ref(&i.container)
    {
        out.push(format!(
            "scripts.installation.container: {:?} isn't an image name",
            i.container
        ));
    }

    let mut keys: Vec<String> = Vec::new();
    if !egg.docker_images.is_empty() {
        match super::compile(egg, install, library) {
            Ok(recipe) => {
                keys.extend(recipe.variables.iter().map(|v| v.key.clone()));
                let known: Vec<&str> = keys
                    .iter()
                    .map(String::as_str)
                    .chain(CONTAINER_VALUES.iter().copied())
                    .collect();
                for key in unknown_placeholders(&egg.startup, &known) {
                    out.push(format!(
                        "startup uses {{{{{key}}}}}, which isn't a variable"
                    ));
                }
                out.extend(clashes(&recipe).into_iter().map(|p| format!("ports: {p}")));
            }
            Err(e) => out.push(e),
        }
    }
    if egg.native.is_some() {
        out.extend(native_problems(egg));
        if let Some(Ok(recipe)) = super::native::compile(egg, "check") {
            keys.extend(recipe.variables.iter().map(|v| v.key.clone()));
        }
    }
    for key in &egg.raptr.admin_ports {
        if !keys.contains(key) && !egg.variables.iter().any(|v| v.env_variable == *key) {
            out.push(format!("raptr.admin_ports: {key} isn't a variable"));
        }
    }
    out
}

/// `native:`'s problems: it compiles, and each OS's start command only uses values it
/// has and never runs through a shell.
fn native_problems(egg: &Egg) -> Vec<String> {
    let mut out = Vec::new();
    let recipe = match super::native::compile(egg, "check") {
        Some(Ok(recipe)) => recipe,
        Some(Err(e)) => return vec![e],
        None => return out,
    };
    out.extend(
        clashes(&recipe)
            .into_iter()
            .map(|p| format!("native: ports: {p}")),
    );
    let native = egg.native.as_ref().expect("checked above");
    let variables: Vec<String> = native
        .get("variables")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| v.get("key")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let known: Vec<&str> = variables
        .iter()
        .map(String::as_str)
        .chain(NATIVE_VALUES.iter().copied())
        .collect();
    for (os, command) in native_commands(native) {
        let at = match os {
            Some(os) => format!("native: startup.command.{os}"),
            None => "native: startup.command".into(),
        };
        for key in unknown_placeholders(&command, &known) {
            out.push(format!("{at} uses {{{{{key}}}}}, which isn't a variable"));
        }
        if let Some(shell) = shell_wrapper(&command) {
            out.push(format!(
                "{at} hands values to {shell}, which reads them as commands: start the \
                 program (or the .bat/.sh file) directly"
            ));
        }
    }
    out
}

/// `native: startup.command`, as one command or one per OS.
fn native_commands(native: &Value) -> Vec<(Option<String>, String)> {
    match native.get("startup").and_then(|s| s.get("command")) {
        Some(Value::String(command)) => vec![(None, command.clone())],
        Some(Value::Object(by_os)) => by_os
            .iter()
            .filter_map(|(os, c)| Some((Some(os.clone()), c.as_str()?.to_string())))
            .collect(),
        _ => Vec::new(),
    }
}

/// The shell a native start command runs its values through (`cmd /c`, `sh -c`,
/// `bash -c`), when it has `{{…}}` values: a value with `&`, `|` or `;` in it would run
/// as a command. Started directly, each value is one argument (and Windows escapes a
/// .bat file's arguments).
pub fn shell_wrapper(command: &str) -> Option<String> {
    if !command.contains("{{") {
        return None;
    }
    let mut words = command.split_whitespace().map(|w| w.trim_matches('"'));
    let program = words.next()?;
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    let flag = words.next()?.to_ascii_lowercase();
    let shell = match (name, flag.as_str()) {
        ("cmd", "/c" | "/k") => "cmd",
        ("sh" | "bash" | "zsh" | "dash" | "ash", "-c") => name,
        ("powershell" | "pwsh", "-command" | "-c") => name,
        _ => return None,
    };
    Some(format!("{shell} {flag}"))
}

/// The `{{…}}` keys in `template` that aren't in `known` (`{{db.…}}` is always fine).
fn unknown_placeholders(template: &str, known: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let Some(end) = rest[start..].find("}}") else {
            out.push("an unclosed {{".into());
            break;
        };
        let key = rest[start + 2..start + end].trim();
        if !key.starts_with("db.") && !known.contains(&key) && !out.iter().any(|k| k == key) {
            out.push(key.to_string());
        }
        rest = &rest[start + end + 2..];
    }
    out
}

/// Ports a new server would listen on twice.
pub fn clashes(recipe: &Recipe) -> Vec<String> {
    let mut out = Vec::new();
    let ports = recipe.ports(&recipe.default_values());
    for (i, (a, pa)) in ports.iter().enumerate() {
        for (b, pb) in &ports[i + 1..] {
            let overlap = pa == pb || *pa == Protocol::Both || *pb == Protocol::Both;
            if a == b && overlap {
                out.push(format!("{a} is used twice"));
            }
        }
    }
    out
}

/// Whether `image` is a Docker image reference: `[registry[:port]/]name[:tag][@digest]`.
pub fn is_image_ref(image: &str) -> bool {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        let component = r"[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*";
        let host = r"(?:[a-zA-Z0-9](?:[a-zA-Z0-9-]*[a-zA-Z0-9])?)(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]*[a-zA-Z0-9])?)*(?::[0-9]+)?";
        regex::Regex::new(&format!(
            r"^(?:{host}/)?{component}(?:/{component})*(?::[\w][\w.-]{{0,127}})?(?:@sha256:[0-9a-f]{{64}})?$"
        ))
        .expect("the image pattern compiles")
    })
    .is_match(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_names() {
        for good in [
            "ghcr.io/xena-studios/raptr-steamcmd:debian",
            "debian:bookworm-slim",
            "alpine",
            "localhost:5000/a/b:1.0",
            "ghcr.io/pelican-eggs/yolks:erlang_27@sha256:786f86cb7f121173991435dea5cc304a588d7992ff5d46ea949a33d7be9a5190",
        ] {
            assert!(is_image_ref(good), "{good}");
        }
        for bad in [
            "",
            "Ghcr.io/x/Y",
            "ghcr.io/x/y:",
            "ghcr.io/x/y@sha256:abc",
            "ghcr.io/x/y z",
            "https://ghcr.io/x/y",
        ] {
            assert!(!is_image_ref(bad), "{bad}");
        }
    }

    #[test]
    fn shells_with_values_are_found() {
        assert_eq!(
            shell_wrapper(r#"cmd /c "{{server_dir}}/start.bat" -name {{NAME}}"#).as_deref(),
            Some("cmd /c")
        );
        assert_eq!(
            shell_wrapper("CMD.EXE /C run.bat {{X}}").as_deref(),
            Some("cmd /c")
        );
        assert_eq!(
            shell_wrapper(r#"/bin/sh -c "./run {{X}}""#).as_deref(),
            Some("sh -c")
        );
        assert_eq!(
            shell_wrapper("bash -c './run {{X}}'").as_deref(),
            Some("bash -c")
        );
        assert_eq!(shell_wrapper("cmd /c run.bat"), None, "no values");
        assert_eq!(
            shell_wrapper(r#""{{server_dir}}/start.bat" -name {{NAME}}"#),
            None
        );
        assert_eq!(shell_wrapper("./bash -x {{X}}"), None);
    }

    #[test]
    fn placeholders_must_be_known() {
        assert_eq!(
            unknown_placeholders("{{A}} {{ B }} {{db.x.host}} {{C}} {{C}}", &["A", "B"]),
            ["C"]
        );
    }
}
