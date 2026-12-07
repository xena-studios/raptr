//! Pterodactyl's egg JSON, in and out: [`import`] reads `PTDL_v1` and `PTDL_v2` eggs
//! (Pterodactyl's and Pelican's, in JSON or YAML) and Raptr's own `egg.yaml`; [`export`]
//! writes `PTDL_v2` JSON that Pterodactyl and Pelican import unchanged, with Raptr's
//! features in an `x-raptr` key they ignore.

use serde_json::{Map, Value, json};

use super::{Egg, FORMAT, INSTALL_FILE};

/// The key that carries [`Settings`] inside an egg's JSON.
pub const RAPTR_KEY: &str = "x-raptr";

/// An egg read from somewhere else, with its install script.
#[derive(Debug, Clone)]
pub struct Imported {
    pub egg: Egg,
    /// The install script's text, for `install.sh`.
    pub install: Option<String>,
    /// What changed on the way in, in plain words.
    pub notes: Vec<String>,
}

/// Reads an egg: Pterodactyl or Pelican (`PTDL_v1`, `PTDL_v2`), as JSON or YAML, or a
/// Raptr `egg.yaml` (whose install script the caller reads from its folder).
pub fn import(text: &str) -> Result<Imported, String> {
    let mut value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(json_error) => serde_norway::from_str(text)
            .map_err(|_| format!("this isn't an egg (not JSON or YAML): {json_error}"))?,
    };
    let Some(object) = value.as_object_mut() else {
        return Err("this isn't an egg: it isn't an object".into());
    };
    let version = object
        .get("meta")
        .and_then(|m| m.get("version"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if version == FORMAT {
        let mut egg: Egg = serde_json::from_value(value).map_err(|e| format!("egg.yaml: {e}"))?;
        egg.normalize();
        egg.check()?;
        return Ok(Imported {
            egg,
            install: None,
            notes: Vec::new(),
        });
    }
    let mut notes = Vec::new();
    match version.as_str() {
        "PTDL_v1" => notes.push("Converted from Pterodactyl's older egg format (PTDL_v1).".into()),
        "PTDL_v2" => {}
        "" => notes.push("The egg doesn't say its format; read as PTDL_v2.".into()),
        other => notes.push(format!("Read {other} as PTDL_v2.")),
    }
    if !object.contains_key("name") || !object.contains_key("startup") {
        return Err("this isn't a Pterodactyl egg: it has no name or startup".into());
    }

    // Records of an export, not part of the egg.
    for key in ["_comment", "exported_at"] {
        object.remove(key);
    }
    object.insert(
        "meta".into(),
        json!({ "version": FORMAT, "update_url": object.get("meta").and_then(|m| m.get("update_url")).cloned().unwrap_or(Value::Null) }),
    );
    if let Some(meta) = object.get_mut("meta").and_then(Value::as_object_mut)
        && meta.get("update_url").is_some_and(Value::is_null)
    {
        meta.remove("update_url");
    }

    // PTDL_v1: one image (`image`) or a list (`images`), not a labelled map.
    if !object.contains_key("docker_images") {
        let mut images = Map::new();
        if let Some(Value::String(image)) = object.get("image")
            && !image.starts_with("data:")
        {
            images.insert(image.clone(), Value::String(image.clone()));
        }
        if let Some(Value::Array(list)) = object.get("images") {
            for image in list.iter().filter_map(Value::as_str) {
                images.insert(image.into(), Value::String(image.into()));
            }
        }
        object.insert("docker_images".into(), Value::Object(images));
    }
    object.remove("image");
    object.remove("images");

    for key in ["features", "file_denylist", "description", "author"] {
        if object
            .get(key)
            .is_some_and(|v| v.is_null() || v.as_str() == Some(""))
        {
            object.remove(key);
        }
    }

    // Pterodactyl stores each config section as JSON inside a string.
    if let Some(config) = object.get_mut("config").and_then(Value::as_object_mut) {
        for key in ["files", "startup", "logs"] {
            let parsed = match config.get(key) {
                Some(Value::String(s)) if s.trim().is_empty() => None,
                Some(Value::String(s)) => Some(
                    serde_json::from_str(s).map_err(|e| format!("config.{key} isn't JSON: {e}"))?,
                ),
                Some(Value::Null) | None => None,
                Some(other) => Some(other.clone()),
            };
            match parsed.filter(|v: &Value| !is_empty_object(v)) {
                Some(v) => {
                    config.insert(key.into(), v);
                }
                None => {
                    config.remove(key);
                }
            }
        }
        if config.get("stop").is_none_or(Value::is_null) {
            // What Pterodactyl and Raptr do without one.
            config.insert("stop".into(), "stop".into());
        }
    } else {
        object.insert("config".into(), json!({ "stop": "stop" }));
    }

    // The install script moves to its own file.
    let mut install = None;
    if let Some(scripts) = object.get_mut("scripts").and_then(Value::as_object_mut) {
        let script = scripts
            .get("installation")
            .and_then(|i| i.get("script"))
            .and_then(Value::as_str)
            .map(|s| s.replace("\r\n", "\n"))
            .filter(|s| !s.trim().is_empty());
        match script {
            Some(text) => {
                let installation = scripts
                    .get_mut("installation")
                    .and_then(Value::as_object_mut)
                    .expect("checked above");
                installation.insert("script".into(), INSTALL_FILE.into());
                installation
                    .entry("container")
                    .or_insert_with(|| "ghcr.io/pterodactyl/installers:debian".into());
                installation
                    .entry("entrypoint")
                    .or_insert_with(|| "bash".into());
                for key in ["container", "entrypoint"] {
                    if installation.get(key).is_some_and(Value::is_null) {
                        installation.insert(
                            key.into(),
                            if key == "container" {
                                "ghcr.io/pterodactyl/installers:debian".into()
                            } else {
                                "bash".into()
                            },
                        );
                    }
                }
                install = Some(if text.ends_with('\n') {
                    text
                } else {
                    format!("{text}\n")
                });
            }
            None => {
                scripts.remove("installation");
            }
        }
    }

    // Raptr's features, and how to run it without a container, ride in `x-raptr`.
    if let Some(mut settings) = object.remove(RAPTR_KEY) {
        if let Some(native) = settings.as_object_mut().and_then(|s| s.remove("native")) {
            object.insert("native".into(), native);
        }
        object.insert("raptr".into(), settings);
    }

    if let Some(Value::Array(variables)) = object.get_mut("variables") {
        for variable in variables.iter_mut().filter_map(Value::as_object_mut) {
            for key in ["description", "rules", "field_type", "default_value"] {
                if variable.get(key).is_some_and(Value::is_null) {
                    variable.remove(key);
                }
            }
            // Pterodactyl keeps values as text; Pelican may list the rules.
            if let Some(value) = variable.get("default_value").filter(|v| !v.is_string()) {
                let text = value.to_string();
                variable.insert("default_value".into(), text.into());
            }
            if let Some(Value::Array(list)) = variable.get("rules") {
                let joined = list
                    .iter()
                    .map(|r| r.as_str().map_or_else(|| r.to_string(), str::to_string))
                    .collect::<Vec<_>>()
                    .join("|");
                variable.insert("rules".into(), joined.into());
            }
            // Pelican's panel keeps the order in `sort`, which the list already has.
            variable.remove("sort");
            if variable.get("description").and_then(Value::as_str) == Some("") {
                variable.remove("description");
            }
        }
    }

    let mut egg: Egg =
        serde_json::from_value(value).map_err(|e| format!("this isn't a usable egg: {e}"))?;
    egg.normalize();
    if egg.docker_images.is_empty() {
        notes.push("The egg names no image to run in.".into());
    }
    Ok(Imported {
        egg,
        install,
        notes,
    })
}

fn is_empty_object(value: &Value) -> bool {
    value.as_object().is_some_and(Map::is_empty)
}

/// Writes `egg` as `PTDL_v2` JSON for Pterodactyl or Pelican. `install` is the install
/// script's text. Without `plain`, Raptr's features go along in `x-raptr`.
pub fn export(egg: &Egg, install: Option<&str>, plain: bool) -> String {
    let stringify = |v: &Option<Value>| -> Value {
        Value::String(match v {
            Some(v) => serde_json::to_string_pretty(v).expect("JSON serializes"),
            None => "{}".into(),
        })
    };
    let variables: Vec<Value> = egg
        .variables
        .iter()
        .map(|v| {
            let mut out = Map::new();
            out.insert("name".into(), v.name.clone().into());
            out.insert("description".into(), v.description.clone().into());
            out.insert("env_variable".into(), v.env_variable.clone().into());
            out.insert("default_value".into(), v.default_value.clone().into());
            out.insert("user_viewable".into(), v.user_viewable.into());
            out.insert("user_editable".into(), v.user_editable.into());
            out.insert("rules".into(), v.rules.clone().into());
            out.insert("field_type".into(), v.field_type.clone().into());
            for (key, value) in &v.extra {
                out.insert(key.clone(), value.clone());
            }
            Value::Object(out)
        })
        .collect();
    let installation = egg.scripts.installation.as_ref();
    let mut out = Map::new();
    out.insert(
        "_comment".into(),
        "Exported from Raptr (https://raptr.dev)".into(),
    );
    out.insert(
        "meta".into(),
        json!({ "version": "PTDL_v2", "update_url": egg.meta.update_url }),
    );
    out.insert(
        "exported_at".into(),
        chrono::Utc::now()
            .format("%Y-%m-%dT%H:%M:%S%:z")
            .to_string()
            .into(),
    );
    out.insert("name".into(), egg.name.clone().into());
    out.insert(
        "author".into(),
        egg.author.clone().unwrap_or_default().into(),
    );
    out.insert(
        "description".into(),
        egg.description.clone().unwrap_or_default().into(),
    );
    out.insert("features".into(), json!(egg.features));
    out.insert("docker_images".into(), json!(egg.docker_images));
    out.insert("file_denylist".into(), json!(egg.file_denylist));
    out.insert("startup".into(), egg.startup.clone().into());
    out.insert(
        "config".into(),
        json!({
            "files": stringify(&egg.config.files),
            "startup": stringify(&egg.config.startup),
            "logs": stringify(&egg.config.logs),
            "stop": egg.config.stop,
        }),
    );
    out.insert(
        "scripts".into(),
        json!({
            "installation": {
                "script": install.unwrap_or_default(),
                "container": installation.map_or("ghcr.io/pterodactyl/installers:debian", |i| i.container.as_str()),
                "entrypoint": installation.map_or("bash", |i| i.entrypoint.as_str()),
            }
        }),
    );
    out.insert("variables".into(), Value::Array(variables));
    for (key, value) in &egg.extra {
        out.insert(key.clone(), value.clone());
    }
    if !plain && (!egg.raptr.is_empty() || egg.native.is_some()) {
        let mut settings = serde_json::to_value(&egg.raptr).expect("settings serialize");
        if let (Some(fields), Some(native)) = (settings.as_object_mut(), &egg.native) {
            fields.insert("native".into(), native.clone());
        }
        out.insert(RAPTR_KEY.into(), settings);
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(out)).expect("JSON serializes");
    text.push('\n');
    text
}
