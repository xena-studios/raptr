//! `share`: a public address for a server through playit.gg.

use std::time::Duration;

use anyhow::{Result, bail};
use raptr_core::Core;

pub(crate) fn share(core: &Core, args: &[String]) -> Result<()> {
    use raptr_core::integrations::playit::Account;
    match (
        args.first().map(String::as_str),
        args.get(1).map(String::as_str),
    ) {
        (Some("link"), _) => {
            let url = core.playit_link()?;
            println!("Open this link and approve Raptr with your playit.gg account:\n{url}");
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let status = core.playit_account();
                match status.account {
                    Account::Linked => break println!("Linked."),
                    Account::Linking { .. } => {}
                    Account::NotLinked => bail!(status.error.unwrap_or_default()),
                }
            }
        }
        (Some("unlink"), _) => core.playit_unlink()?,
        (Some(id), Some("on")) => core.playit_share(id)?,
        (Some(id), Some("off")) => core.playit_unshare(id)?,
        (Some(id), _) => {
            let status = core.playit_status(id);
            println!(
                "[ {} ] {}",
                status.phase.label(),
                status.address.unwrap_or_default()
            );
            if let Some(message) = status.message {
                println!("{message}");
            }
        }
        (None, _) => println!("{:?}", core.playit_account().account),
    }
    Ok(())
}
