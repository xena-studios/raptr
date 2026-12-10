//! `schedules`: list, run, enable and disable a server's schedules.

use std::time::Duration;

use anyhow::{Context, Result};
use raptr_core::Core;
use serde_json::{Value, json};

use crate::print_json;

use super::run::print_console;

pub(crate) fn schedules(core: &Core, args: &[String], json_out: bool) -> Result<()> {
    let id = args.first().context("which server?")?;
    let which = || args.get(2).context("which schedule? see `schedules <id>`");
    match args.get(1).map(String::as_str) {
        Some("templates") => {
            for (i, t) in core.schedule_templates(id).iter().enumerate() {
                println!(
                    "{}. {:<30} {:<32} {}",
                    i + 1,
                    t.title,
                    t.schedule.when.describe(),
                    t.schedule.summary()
                );
            }
        }
        Some("add") => {
            let n: usize = args.get(2).context("which template number?")?.parse()?;
            let template = core
                .schedule_templates(id)
                .into_iter()
                .nth(n.saturating_sub(1))
                .context("no template with that number; see `templates`")?;
            let added = core.add_schedule(id, template.schedule)?;
            println!("Added \"{}\" as {}.", added.name, added.id);
        }
        Some("delete") => core.delete_schedule(id, which()?)?,
        Some("enable") => core.set_schedule_enabled(id, which()?, true)?,
        Some("disable") => core.set_schedule_enabled(id, which()?, false)?,
        Some("run") => {
            let sid = which()?;
            core.run_schedule_now(id, sid)?;
            while core.schedule_running(id, sid) {
                print_console(core);
                std::thread::sleep(Duration::from_millis(100));
            }
            print_console(core);
            core.shutdown(Duration::from_secs(5));
        }
        _ => {
            let list = core.schedules(id)?;
            if json_out {
                let list: Vec<Value> = list
                    .iter()
                    .map(|s| {
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "enabled": s.enabled,
                            "when": s.when.describe(),
                            "status": s.status(),
                            "summary": s.summary(),
                            "last_ok": s.last_ok,
                            "last_message": s.last_message,
                        })
                    })
                    .collect();
                return print_json(&Value::Array(list));
            }
            for s in list {
                println!(
                    "{:<16} {:<30} {:<4} {:<48} {}",
                    s.id,
                    s.name,
                    if s.enabled { "on" } else { "off" },
                    s.status(),
                    s.summary()
                );
            }
        }
    }
    Ok(())
}
