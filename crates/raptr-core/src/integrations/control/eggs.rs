//! The egg methods: `eggs_search` (every kind of server Raptr can make, in the library or
//! imported, with how it runs here and its settings), `versions` (of an egg that runs on
//! this computer), `egg_import` and `egg_export`.

use serde_json::Value;

use crate::Core;
use crate::catalog::egg::{self, ptdl};
use crate::catalog::library::Category;
use crate::model::BackendKind;
use crate::protocol as p;

use super::methods::{confirm_if_ai, parse, reply, settings_of};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &["eggs_search", "versions", "egg_import", "egg_export"];

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "eggs_search" => {
            let q: p::EggsSearch = parse(params)?;
            reply(search(
                core,
                q.query.as_deref().unwrap_or_default(),
                q.category,
                q.limit.unwrap_or(20).clamp(1, 400) as usize,
            ))
        }
        "versions" => {
            let q: p::VersionsQuery = parse(params)?;
            // An egg id, or a server's recipe (from list_servers), for changing version.
            let recipe = match core.recipe(&q.egg) {
                Some(recipe) => recipe,
                None => core
                    .egg_recipe(&q.egg, Some(BackendKind::Native))
                    .map_err(|e| RpcError::params(e.to_string()))?,
            };
            let limit = q.limit.unwrap_or(50).clamp(1, 1000) as usize;
            reply(
                core.versions(&recipe.id)
                    .await?
                    .into_iter()
                    .filter(|v| q.include_unstable || v.stable)
                    .take(limit)
                    .map(|v| p::GameVersion {
                        id: v.id,
                        stable: v.stable,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "egg_import" => {
            let q: p::EggImport = parse(params)?;
            confirm_if_ai(
                q.confirm,
                "An imported egg can run commands on this computer; import only eggs the user \
                 trusts.",
            )?;
            let (recipe, notes) = match (q.path, q.url) {
                (Some(path), None) => core.import_egg(std::path::Path::new(&path))?,
                (None, Some(url)) => core.import_egg_from_url(&url).await?,
                _ => return Err(RpcError::params("pass \"path\" or \"url\"")),
            };
            reply(p::EggImported {
                egg: recipe
                    .id
                    .strip_suffix("-native")
                    .unwrap_or(&recipe.id)
                    .to_string(),
                name: recipe.name,
                notes,
            })
        }
        "egg_export" => {
            let q: p::EggExport = parse(params)?;
            let (found, install) = find(core, &q.egg)?;
            reply(p::EggExported {
                json: ptdl::export(&found, install.as_deref(), q.plain),
                name: found.name,
                format: "PTDL_v2".into(),
            })
        }
        _ => Err(RpcError::new(
            RpcError::NO_METHOD,
            format!("no method {method:?}"),
        )),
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

fn category(c: Category) -> p::EggCategory {
    match c {
        Category::Minecraft => p::EggCategory::Minecraft,
        Category::Games => p::EggCategory::Games,
        Category::Voice => p::EggCategory::Voice,
        Category::Apps => p::EggCategory::Apps,
        Category::Other => p::EggCategory::Other,
    }
}

/// The eggs whose name, description or category has every word of `query`: the
/// library's (ones that run on this computer first), then imported ones, plus matching
/// presets.
fn search(core: &Core, query: &str, wanted: Option<p::EggCategory>, limit: usize) -> p::EggsFound {
    let entry = |egg: &str, name: &str, description: &str, category, runs: Vec<p::Runtime>| {
        let recipe = core.egg_recipe(egg, None).ok();
        p::EggEntry {
            egg: egg.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            category,
            runs,
            can_run: None,
            note: None,
            has_versions: recipe.as_ref().is_some_and(|r| r.provider.has_versions()),
            eula: recipe.as_ref().and_then(|r| r.eula).map(|e| p::Eula {
                title: e.title().into(),
                url: e.url().into(),
            }),
            variables: recipe.as_ref().map(settings_of).unwrap_or_default(),
            imported: false,
        }
    };
    let mut entries = Vec::new();
    let mut total = 0;
    for e in core
        .library()
        .iter()
        .filter(|e| wanted.is_none_or(|c| category(e.category) == c) && e.matches(query))
    {
        total += 1;
        if entries.len() < limit {
            let mut runs = Vec::new();
            if e.native.is_some() {
                runs.push(p::Runtime::Native);
            }
            if e.container {
                runs.push(p::Runtime::Container);
            }
            let mut found = entry(&e.id, &e.name, &e.description, category(e.category), runs);
            found.can_run = Some(e.arch_fit().can_run());
            found.note = e.arch_fit().note().map(str::to_string);
            entries.push(found);
        }
    }
    if wanted.is_none_or(|c| c == p::EggCategory::Imported) {
        for (id, imported) in core.imported_eggs() {
            let text = format!(
                "{} {}",
                imported.name,
                imported.description.as_deref().unwrap_or_default()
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
                if imported.native.is_some() {
                    runs.push(p::Runtime::Native);
                }
                if !imported.docker_images.is_empty() {
                    runs.push(p::Runtime::Container);
                }
                let description = egg::native::first_sentence(
                    imported.description.as_deref().unwrap_or_default(),
                );
                let mut found = entry(
                    &id,
                    &imported.name,
                    &description,
                    p::EggCategory::Imported,
                    runs,
                );
                found.imported = true;
                entries.push(found);
            }
        }
    }
    // Presets: one-click starting points, made with create_server's "preset".
    let presets = core
        .presets()
        .into_iter()
        .filter(|preset| {
            wanted.is_none_or(|c| c == p::EggCategory::Minecraft) && preset.matches(query)
        })
        .map(|preset| p::PresetEntry {
            addons: preset.addons.iter().map(|a| a.name.clone()).collect(),
            whitelist: preset.turns_whitelist_on(),
            preset: preset.id,
            name: preset.name,
            description: preset.description,
            egg: preset.egg,
        })
        .collect();
    p::EggsFound {
        total,
        entries,
        presets,
    }
}
