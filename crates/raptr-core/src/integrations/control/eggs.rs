//! The egg methods: `eggs_search` (every kind of server Raptr can make, in the library or
//! imported, with how it runs here and its settings), `versions` (of an egg that runs on
//! this computer), `egg_import` and `egg_export`.

use serde_json::{Value, json};

use crate::Core;
use crate::catalog::egg::{self, ptdl};
use crate::catalog::library::Category;
use crate::model::BackendKind;

use super::methods::{opt_bool, opt_str, opt_u64, req_str, variables_json};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &["eggs_search", "versions", "egg_import", "egg_export"];

pub(super) async fn dispatch(core: &Core, method: &str, p: &Value) -> RpcResult {
    match method {
        "eggs_search" => search(
            core,
            opt_str(p, "query")?.unwrap_or_default(),
            opt_str(p, "category")?,
            opt_u64(p, "limit")?.unwrap_or(20).clamp(1, 400) as usize,
        ),
        "versions" => {
            let egg = req_str(p, "egg")?;
            let recipe = core
                .egg_recipe(egg, Some(BackendKind::Native))
                .map_err(|e| RpcError::params(e.to_string()))?;
            let all = opt_bool(p, "include_unstable")?;
            let limit = opt_u64(p, "limit")?.unwrap_or(50).clamp(1, 1000) as usize;
            let versions: Vec<Value> = core
                .versions(&recipe.id)
                .await?
                .into_iter()
                .filter(|v| all || v.stable)
                .take(limit)
                .map(|v| json!({ "id": v.id, "stable": v.stable }))
                .collect();
            Ok(Value::Array(versions))
        }
        "egg_import" => {
            let (recipe, notes) = match (opt_str(p, "path")?, opt_str(p, "url")?) {
                (Some(path), None) => core.import_egg(std::path::Path::new(path))?,
                (None, Some(url)) => core.import_egg_from_url(url).await?,
                _ => return Err(RpcError::params("pass \"path\" or \"url\"")),
            };
            let id = recipe
                .id
                .strip_suffix("-native")
                .unwrap_or(&recipe.id)
                .to_string();
            Ok(json!({ "egg": id, "name": recipe.name, "notes": notes }))
        }
        "egg_export" => {
            let id = req_str(p, "egg")?;
            let plain = opt_bool(p, "plain")?;
            let (found, install) = find(core, id)?;
            Ok(json!({
                "name": found.name,
                "format": "PTDL_v2",
                "json": ptdl::export(&found, install.as_deref(), plain),
            }))
        }
        _ => Err(RpcError::new(RpcError::FAILED, "no such method")),
    }
}

/// An egg by library id or imported id, with its install script.
fn find(core: &Core, id: &str) -> Result<(egg::Egg, Option<String>), RpcError> {
    if let Ok(found) = crate::catalog::library::egg(id) {
        let install = crate::catalog::library::install_script(id, &found).map(str::to_string);
        return Ok((found, install));
    }
    let dir = core.paths().eggs().join(id);
    if !id.contains(['/', '\\', '.']) && dir.is_dir() {
        return egg::read_folder(&dir).map_err(RpcError::params);
    }
    Err(RpcError::params(format!("no egg {id:?}; call eggs_search")))
}

/// The eggs whose name, description or category has every word of `query`: the
/// library's (ones that run on this computer first), then imported ones, plus matching
/// presets.
fn search(core: &Core, query: &str, category: Option<&str>, limit: usize) -> RpcResult {
    let category = match category {
        None | Some("") => None,
        Some(word) => Some(
            Category::ALL
                .into_iter()
                .find(|c| c.label().eq_ignore_ascii_case(word))
                .ok_or_else(|| {
                    RpcError::params("\"category\" is one of minecraft, games, voice, apps, other")
                })?,
        ),
    };
    let describe = |id: &str, name: &str, description: &str, category: &str, runs: Vec<&str>| {
        let recipe = core.egg_recipe(id, None).ok();
        json!({
            "egg": id,
            "name": name,
            "description": description,
            "category": category,
            "runs": runs,
            "has_versions": recipe.as_ref().is_some_and(|r| r.provider.has_versions()),
            "eula": recipe.as_ref().and_then(|r| r.eula).map(|e| json!({ "title": e.title(), "url": e.url() })),
            "variables": recipe.as_ref().map(variables_json).unwrap_or_default(),
        })
    };
    let mut entries: Vec<Value> = Vec::new();
    let mut total = 0;
    for e in core
        .library()
        .iter()
        .filter(|e| category.is_none_or(|c| e.category == c) && e.matches(query))
    {
        total += 1;
        if entries.len() < limit {
            let runs = [
                e.native.as_ref().map(|_| "native"),
                e.container.then_some("container"),
            ]
            .into_iter()
            .flatten()
            .collect();
            let mut v = describe(
                &e.id,
                &e.name,
                &e.description,
                &e.category.label().to_lowercase(),
                runs,
            );
            v["can_run"] = json!(e.arch_fit().can_run());
            v["note"] = json!(e.arch_fit().note());
            entries.push(v);
        }
    }
    if category.is_none() {
        for (id, found) in core.imported_eggs() {
            let text = format!(
                "{} {}",
                found.name,
                found.description.as_deref().unwrap_or_default()
            )
            .to_lowercase();
            if !query
                .split_whitespace()
                .all(|w| text.contains(&w.to_lowercase()))
            {
                continue;
            }
            total += 1;
            if entries.len() < limit {
                let mut runs = Vec::new();
                if found.native.is_some() {
                    runs.push("native");
                }
                if !found.docker_images.is_empty() {
                    runs.push("container");
                }
                let description =
                    egg::native::first_sentence(found.description.as_deref().unwrap_or_default());
                let mut v = describe(&id, &found.name, &description, "imported", runs);
                v["imported"] = json!(true);
                entries.push(v);
            }
        }
    }
    // Presets: one-click starting points, made with create_server's "preset".
    let presets: Vec<Value> = core
        .presets()
        .into_iter()
        .filter(|preset| category.is_none_or(|c| c == Category::Minecraft) && preset.matches(query))
        .map(|preset| {
            json!({
                "preset": preset.id,
                "name": preset.name,
                "description": preset.description,
                "egg": preset.egg,
                "addons": preset.addons.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({ "total": total, "entries": entries, "presets": presets }))
}
