//! `addons`: search, install, list, update and remove plugins and mods.

use anyhow::{Context, Result, bail};
use raptr_core::Core;
use serde_json::{Value, json};

use crate::print_json;

pub(crate) fn addons(core: &Core, args: &[String], json_out: bool) -> Result<()> {
    use raptr_core::catalog::recipe::AddonKind;
    use raptr_core::minecraft::modrinth::Search;
    let id = args.first().context("which server?")?;
    let kind = match args.get(1).map(String::as_str) {
        Some("plugin") => AddonKind::Plugin,
        Some("mod") => AddonKind::Mod,
        Some("datapack") => AddonKind::Datapack,
        _ => bail!(
            "say which kind: plugin, mod or datapack (this server takes {:?})",
            core.addon_kinds(id)
        ),
    };
    match args.get(2).map(String::as_str) {
        Some("search") => {
            let search = Search {
                query: args[3..].join(" "),
                ..Search::default()
            };
            let hits = core.block_on(core.search_addons(id, kind, search))?;
            if json_out {
                let hits: Vec<Value> = hits
                    .iter()
                    .map(|h| {
                        json!({
                            "project_id": h.project_id,
                            "slug": h.slug,
                            "title": h.title,
                            "author": h.author,
                            "downloads": h.downloads,
                            "description": h.description,
                        })
                    })
                    .collect();
                return print_json(&Value::Array(hits));
            }
            for hit in hits {
                println!(
                    "{:<10} {:<30} {:>10} downloads  {}",
                    hit.project_id, hit.title, hit.downloads, hit.author
                );
            }
        }
        Some("info") => {
            let page = core.block_on(core.addon_project(
                id,
                kind,
                args.get(3).context("which project?")?,
            ))?;
            if json_out {
                return print_json(&serde_json::to_value(&page)?);
            }
            println!("{} ({})", page.title, page.slug);
            println!("{}", page.description);
            println!("{}", page.links.page);
            match page.versions.first() {
                Some(newest) => println!(
                    "{} versions fit this server; newest {} ({})",
                    page.versions.len(),
                    newest.number,
                    newest.id
                ),
                None => println!("No version fits this server."),
            }
            if let Some(installed) = &page.installed {
                println!("Installed: {}", installed.file);
            }
        }
        Some("install") => {
            let files = core.block_on(core.install_addon(
                id,
                kind,
                args.get(3).context("which project id?")?,
                args.get(4).map(String::as_str),
            ))?;
            println!("Installed {}.", files.join(", "));
        }
        Some("update") => println!(
            "Updated to {}.",
            core.block_on(core.update_addon(id, kind, args.get(3).context("which file?")?))?
        ),
        Some("remove") => core.remove_addon(id, kind, args.get(3).context("which file?")?)?,
        Some("disable") => println!(
            "{}",
            core.set_addon_enabled(id, kind, args.get(3).context("which file?")?, false)?
        ),
        Some("enable") => println!(
            "{}",
            core.set_addon_enabled(id, kind, args.get(3).context("which file?")?, true)?
        ),
        _ => {
            let items = core.block_on(core.installed_addons(id, kind, true))?;
            if json_out {
                let items: Vec<Value> = items
                    .iter()
                    .map(|i| {
                        json!({
                            "file": i.file,
                            "name": i.name(),
                            "enabled": i.enabled,
                            "project_id": i.project_id,
                            "version": i.version,
                            "update": i.update,
                        })
                    })
                    .collect();
                return print_json(&Value::Array(items));
            }
            for item in items {
                println!(
                    "{:<40} {:<24} {:<20} {}{}",
                    item.file,
                    item.name(),
                    item.version
                        .clone()
                        .unwrap_or_else(|| "(not on Modrinth)".into()),
                    if item.enabled { "" } else { "[disabled] " },
                    item.update
                        .as_ref()
                        .map(|u| format!("update: {u}"))
                        .unwrap_or_default()
                );
            }
        }
    }
    Ok(())
}
