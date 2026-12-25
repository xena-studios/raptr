//! Talking to the world outside the engine: the control API (for the MCP server and
//! the CLI), `CLAUDE.md` / `AGENTS.md` files, the person's editors and terminals
//! (`tools`) and AI tools (`ai_tools`), playit.gg sharing, UPnP and addresses, webhook
//! alerts, DNS lookups for a server's domain, the update check, and Raptr Cloud (`link`).

pub mod agent_guide;
pub mod ai_tools;
pub mod alerts;
pub mod control;
pub mod dns;
pub mod github;
pub mod link;
pub mod machines;
pub mod network;
pub mod playit;
pub mod release;
pub mod tools;
pub mod uninstall;
pub mod updates;
