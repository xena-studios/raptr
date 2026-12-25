//! The control API: how other programs (the MCP server, the CLI) drive the one process
//! that owns the servers.
//!
//! Exactly one process owns a data folder's servers: the desktop app or `raptr serve`.
//! It serves this API; everything else is a thin client.
//!
//! - **Transport.** Unix: a socket at `<data>/control.sock`, readable by its owner
//!   only (0600). Windows: `127.0.0.1` on a random port, written with a random token to
//!   `<data>/control.json` (inside the user's own profile); the first request must be
//!   `hello` with that token.
//! - **Protocol.** JSON-RPC 2.0, one JSON object per line, in both directions:
//!   `{"jsonrpc":"2.0","id":1,"method":"start","params":{"id":"my-smp"}}` →
//!   `{"jsonrpc":"2.0","id":1,"result":{…}}` or `{…,"error":{"code":…,"message":…}}`.
//! - **Who's asking.** `hello` may carry `"client"`: `"mcp"` for AI tools (`raptr mcp`).
//!   Like the token, it belongs to the connection, not the method: the activity log
//!   credits that connection's changes to an AI tool, and everything else to the person.
//! - **Who may.** Every method needs a permission ([`proto::Permission`], in the
//!   protocol's method table); [`authorize`] checks the connection's [`Caller`] before
//!   anything runs. The machine's owner (this socket, SSH, the app's window) may do
//!   everything. A Raptr Cloud caller has its link token's [`Perms`]: permissions on
//!   every server (`machine`), on single servers, and on the servers in a sidebar group,
//!   as this engine files them (the server's `group`), so moving a server between groups
//!   changes who may touch it, and changing a server's group needs `admin`. Then:
//!   - `admin` methods need `admin` machine-wide. That includes `create_server`: it
//!     picks an egg, ports and disk, which is code on the machine, so operators don't
//!     add servers.
//!   - every other method that names a server (its `id`) needs the permission on that
//!     server; the rest (listing, searching eggs, uploads' later chunks) need it on some
//!     server, and what they return is limited to servers the caller has `status` on
//!     (`list_servers`, events, `activity_export`, `blueprint_network`). What's about the
//!     whole computer is `admin`'s: `doctor`, `router_info`, `upnp_mappings`; `hello`
//!     leaves the data folder out for Raptr Cloud callers, and `server_deleted` reaches
//!     only callers with `status` machine-wide or on that server by its id.
//!   - a **protected** server (its `protected` setting, which needs `admin` to change)
//!     keeps [`PROTECTED_ONLY`] for tokens whose perms say `protected` (owners and
//!     admins): kill, delete, restores, a world reset, deleting a world or a backup,
//!     version changes, updates, reinstalls, blueprint links, pins, settings and syncs,
//!     and settings values, Java and automatic updates in `server_settings_set`. Deleting
//!     files keeps its usual permission (they go to the trash). A Raptr Cloud caller's
//!     power actions there need a `reason` ([`RpcError::REASON_REQUIRED`] otherwise),
//!     which the activity log records.
//!   - a server that runs **on the computer itself** (`native`, not in a container):
//!     changing its files or add-ons, or what it runs, is running programs as the
//!     computer's owner, so Raptr Cloud callers need `admin` machine-wide for it
//!     ([`NATIVE_REFUSED`] otherwise). That's every `files.write` and `addons` method,
//!     `server_settings_set` with `values` or `java`, `change_version`, `update_server`,
//!     `reinstall`, `blueprint_link`, `blueprint_sync`, `apply_fix`, a network sync
//!     (`blueprint_network_power`) and a schedule's update step. Power, the console,
//!     reading files, backups and switching worlds stay as they are.
//!   - **schedules** run their steps later as the server's own job, so saving, running or
//!     turning one on needs each step's permission now (`console.send` for commands and
//!     messages, `power`, `backups`, `settings` for an update) and, on a protected
//!     server, `protected` for power and update steps: nobody is there to give a reason
//!     when it runs. A schedule saved by someone with the rights keeps running.
//!   - **blueprints** through Raptr Cloud come from Git addresses only, never a folder
//!     or a `file://` address on the computer, and only callers with `admin` link a
//!     trusted one (`trusted` is turned off for the rest). Parse errors never quote the
//!     file's lines.
//!   - SFTP imports (`sftp_host_key`, `files_sftp_import`) reach only public addresses
//!     for Raptr Cloud callers, as `files_pull` does for everyone.
//! - **Safety.** Destructive methods (`delete_server`, `backup_restore`, `delete_file`)
//!   need `"confirm": true`. Files are confined to the server's folder by
//!   [`crate::storage::files`].
//!
//! [`Client`] is a small blocking client for it.

mod app;
mod backups;
mod blueprints;
mod claim;
mod client;
mod console;
mod database_browser;
mod databases;
mod db_health;
mod eggs;
mod game;
pub mod github;
mod link;
mod machines;
mod manage;
mod methods;
mod share;
mod transfer;
mod uninstall;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{
    AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _,
};
use tokio::sync::{broadcast, mpsc, watch};

use crate::Core;
use crate::protocol as proto;
use crate::storage::paths::Paths;

use console::{Consoles, event_tap};
use methods::dispatch;

pub use claim::{Claim, HANDOFFS, claim, claim_with};
pub use client::{Client, RawStream, Tail, TailLine, open_raw};
pub use databases::call as call_databases;
pub use game::call as call_game;
pub use methods::{details, method_names, server_json, state_word, summary};

/// The socket's file name in the data folder (Unix).
pub const SOCKET_FILE: &str = "control.sock";
/// Where the port and token are written (Windows).
pub const ENDPOINT_FILE: &str = "control.json";

/// Requests bigger than this are refused (it bounds `write_file`: a 4 MB file is at
/// most 24 MB of JSON, every byte escaped as `\uXXXX`).
const MAX_LINE: u64 = 32 * 1024 * 1024;
/// Console lines kept per server for `console_tail`.
const CONSOLE_KEEP: usize = 2000;
/// Longer console lines are cut.
const MAX_CONSOLE_LINE: usize = 4096;

// Errors -------------------------------------------------------------------------

/// Why a control request failed, from the client's side.
#[derive(Debug, Clone)]
pub enum ControlError {
    /// Nothing is serving this data folder: the app isn't running.
    NotRunning(String),
    /// The socket broke, timed out, or something else went wrong on the way. The
    /// request may have reached the owner (and been done).
    Io(String),
    /// The request couldn't be sent, so the owner never saw it: safe to retry.
    NotSent(String),
    /// The owner answered with an error (bad input, "Stop the server first", …).
    Remote { code: i64, message: String },
    /// Another machine couldn't be reached over SSH, or isn't running Raptr.
    Machine(crate::integrations::machines::MachineError),
    /// A machine couldn't be reached through Raptr Cloud (a bad or revoked API token, an
    /// unknown machine, one that's offline), in words.
    Cloud(String),
}

impl std::fmt::Display for ControlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ControlError::NotRunning(why) => write!(
                f,
                "Raptr isn't running ({why}). Open the app, or run `raptr serve`."
            ),
            ControlError::Io(message) | ControlError::NotSent(message) => {
                write!(f, "couldn't talk to Raptr: {message}")
            }
            ControlError::Remote { message, .. } => f.write_str(message),
            ControlError::Machine(e) => e.fmt(f),
            ControlError::Cloud(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ControlError {}

/// Why the control server couldn't start.
#[derive(Debug)]
pub enum StartError {
    /// Another process (the app, or `raptr run`) already serves this data
    /// folder and answered.
    AlreadyRunning,
    Io(String),
    /// The data folder's lock can't be taken here (a network file system), saying why.
    Lock(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::AlreadyRunning => f.write_str(
                "Raptr is already running for this data folder (the app, or `raptr serve`)",
            ),
            StartError::Io(message) => write!(f, "couldn't start the control socket: {message}"),
            StartError::Lock(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for StartError {}

#[derive(Debug)]
struct RpcError {
    code: i64,
    message: String,
}

impl RpcError {
    const PARSE: i64 = -32700;
    const INVALID_REQUEST: i64 = -32600;
    const NO_METHOD: i64 = -32601;
    const INVALID_PARAMS: i64 = -32602;
    /// The engine refused (unknown server, wrong state, IO error).
    pub const FAILED: i64 = -32000;
    /// A destructive method without `"confirm": true`.
    pub const NEEDS_CONFIRM: i64 = -32001;
    const UNAUTHORIZED: i64 = -32002;
    /// It changed since the caller read it (`write_file` with `expected_modified`).
    pub const CONFLICT: i64 = -32003;
    /// The caller isn't allowed to do this.
    pub const FORBIDDEN: i64 = -32004;
    /// A power action on a protected server through Raptr Cloud, without a reason.
    pub const REASON_REQUIRED: i64 = -32005;
    /// No such thing: an unknown server, or an add-on its source doesn't have. The app
    /// shows its "Nothing here" page for it.
    pub const NOT_FOUND: i64 = -32006;

    fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn params(message: impl Into<String>) -> Self {
        Self::new(Self::INVALID_PARAMS, message)
    }
}

impl From<crate::Error> for RpcError {
    fn from(e: crate::Error) -> Self {
        let code = match e {
            crate::Error::Conflict(_) => Self::CONFLICT,
            crate::Error::UnknownServer(_) | crate::Error::NotFound(_) => Self::NOT_FOUND,
            _ => Self::FAILED,
        };
        Self::new(code, e.to_string())
    }
}

type RpcResult = Result<Value, RpcError>;

// Callers ------------------------------------------------------------------------

/// Who a connection's requests come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// The machine's own user: the local socket (owner-only), `raptr proxy` over SSH
    /// (signed in as that user), and the desktop app's window. May do everything.
    Owner,
    /// Someone through Raptr Cloud, with a link token the engine checked: what its
    /// `perms` allow, and never a `local_only` method.
    Link(LinkCaller),
    /// Someone at this computer with only these permissions (for testing the check).
    #[cfg(test)]
    Granted(Perms),
}

/// A Raptr Cloud caller, from its link token's claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCaller {
    pub user: String,
    pub org: String,
    pub device: String,
    /// Their display name (the token's `name`).
    pub name: String,
    /// Their team role (the token's `role`), for show only.
    pub role: Option<String>,
    pub perms: Perms,
}

/// What a link token's `perms` grant: permissions on every server (`machine`), on single
/// servers by id, and on the servers in a sidebar group (as this engine files them), plus
/// whether protected servers' kill, delete, restore and version changes are allowed.
/// `admin` is only ever machine-wide: grants can't give it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Perms {
    pub machine: BTreeSet<proto::Permission>,
    pub servers: BTreeMap<String, BTreeSet<proto::Permission>>,
    pub groups: BTreeMap<String, BTreeSet<proto::Permission>>,
    pub protected: bool,
}

impl Perms {
    /// Everything, protected servers included: the machine's owner.
    pub fn all() -> Perms {
        Perms {
            machine: proto::Permission::ALL.into_iter().collect(),
            protected: true,
            ..Perms::default()
        }
    }

    /// Only these, machine-wide.
    pub fn machine(permissions: &[proto::Permission]) -> Perms {
        Perms {
            machine: permissions.iter().copied().collect(),
            ..Perms::default()
        }
    }

    /// From a token's `perms` claim: the array form (`["*"]` is the owner: everything,
    /// protected too; other names are machine-wide permissions) or the object form
    /// `{ machine, servers, groups, protected }`. Names this engine doesn't know are left
    /// out (and `admin` from servers and groups). `None` when it isn't either shape.
    pub fn from_claim(claim: &Value) -> Option<Perms> {
        fn names(list: &Value) -> Option<Vec<&str>> {
            list.as_array()?
                .iter()
                .map(|n| n.as_str().filter(|s| !s.is_empty()))
                .collect()
        }
        fn known(names: &[&str], admin: bool) -> BTreeSet<proto::Permission> {
            proto::Permission::ALL
                .into_iter()
                .filter(|p| admin || *p != proto::Permission::Admin)
                .filter(|p| names.contains(&p.name()))
                .collect()
        }
        fn scoped(map: Option<&Value>) -> Option<BTreeMap<String, BTreeSet<proto::Permission>>> {
            let Some(map) = map.filter(|m| !m.is_null()) else {
                return Some(BTreeMap::new());
            };
            let mut out = BTreeMap::new();
            for (key, list) in map.as_object()? {
                let set = known(&names(list)?, false);
                if !key.is_empty() && !set.is_empty() {
                    out.insert(key.clone(), set);
                }
            }
            Some(out)
        }
        if claim.is_array() {
            let names = names(claim)?;
            if names.contains(&"*") {
                return Some(Perms::all());
            }
            return Some(Perms {
                machine: known(&names, true),
                ..Perms::default()
            });
        }
        let object = claim.as_object()?;
        let machine = match object.get("machine").filter(|m| !m.is_null()) {
            Some(list) => {
                let names = names(list)?;
                if names.contains(&"*") {
                    proto::Permission::ALL.into_iter().collect()
                } else {
                    known(&names, true)
                }
            }
            None => BTreeSet::new(),
        };
        let protected = match object.get("protected").filter(|p| !p.is_null()) {
            Some(p) => p.as_bool()?,
            None => false,
        };
        Some(Perms {
            machine,
            servers: scoped(object.get("servers"))?,
            groups: scoped(object.get("groups"))?,
            protected,
        })
    }

    /// Grants nothing anywhere (such a token is refused).
    pub fn is_empty(&self) -> bool {
        self.machine.is_empty() && self.servers.is_empty() && self.groups.is_empty()
    }

    /// Whether `permission` is held on server `id`, which is in `group`.
    pub fn allows_on(&self, permission: proto::Permission, id: &str, group: Option<&str>) -> bool {
        self.machine.contains(&permission)
            || (permission != proto::Permission::Admin
                && (self
                    .servers
                    .get(id)
                    .is_some_and(|p| p.contains(&permission))
                    || group
                        .and_then(|g| self.groups.get(g))
                        .is_some_and(|p| p.contains(&permission))))
    }

    /// Whether `permission` is held anywhere (`admin` only counts machine-wide).
    pub fn anywhere(&self, permission: proto::Permission) -> bool {
        self.machine.contains(&permission)
            || (permission != proto::Permission::Admin
                && self
                    .servers
                    .values()
                    .chain(self.groups.values())
                    .any(|p| p.contains(&permission)))
    }

    /// As `hello` shows it.
    pub fn view(&self) -> proto::CallerPerms {
        let list = |set: &BTreeSet<proto::Permission>| set.iter().copied().collect();
        proto::CallerPerms {
            machine: list(&self.machine),
            servers: self
                .servers
                .iter()
                .map(|(k, v)| (k.clone(), list(v)))
                .collect(),
            groups: self
                .groups
                .iter()
                .map(|(k, v)| (k.clone(), list(v)))
                .collect(),
            protected: self.protected,
        }
    }
}

pub(crate) use crate::server::Access;

/// Looks up what checks need to know about a server (`None`: no such server).
pub(crate) type Lookup<'a> = &'a dyn Fn(&str) -> Option<Access>;

/// What protected servers keep for callers whose perms say `protected` (owners and
/// admins): what can't be undone (kill, delete, restores, a world reset, deleting a
/// world or a backup) and what changes the version that runs (version changes, updates,
/// reinstalls, blueprint links, pins and syncs). `server_settings_set` joins them when it
/// changes settings values, Java or automatic updates ([`changes_what_runs`]).
const PROTECTED_ONLY: &[&str] = &[
    "kill",
    "delete_server",
    "backup_restore",
    "backup_restore_files",
    "backup_delete",
    "world_reset",
    "game_world_delete",
    "change_version",
    "update_server",
    "reinstall",
    "blueprint_link",
    "blueprint_sync",
    "blueprint_pin",
    "blueprint_promote",
    "blueprint_settings",
];

/// What a Raptr Cloud caller without machine-wide `admin` can't do on a server that runs
/// on the computer itself (see [`changes_what_runs`]).
pub(crate) const NATIVE_REFUSED: &str = "This server runs directly on its owner's computer, so \
     changing its files, add-ons or settings could run programs there. Only the owner or an \
     admin of the whole machine can. Ask them to make the change, or to set the server up \
     again in a container, which teammates can manage safely.";

/// Methods that change what a server runs beyond its files and add-ons (which are every
/// `files.write` and `addons` method): a new version or build, a reinstall, a blueprint's
/// files and plugins, a diagnosis' fix (Java, an add-on).
const CHANGES_WHAT_RUNS: &[&str] = &[
    "change_version",
    "update_server",
    "reinstall",
    "blueprint_link",
    "blueprint_sync",
    "apply_fix",
];

/// Whether `method` with `params` changes the code a server runs: its files, add-ons,
/// settings values (start command, flags), Java, version, build or blueprint. On a server
/// that runs on the computer itself that's running programs as its owner, so Raptr Cloud
/// callers need machine-wide `admin` for it there.
fn changes_what_runs(method: &str, needed: proto::Permission, params: &Value) -> bool {
    matches!(
        needed,
        proto::Permission::FilesWrite | proto::Permission::Addons
    ) || CHANGES_WHAT_RUNS.contains(&method)
        || (method == "server_settings_set" && given(params, &["values", "java"]))
}

/// Whether any of `fields` is in `params` (and not null).
fn given(params: &Value, fields: &[&str]) -> bool {
    fields
        .iter()
        .any(|f| params.get(f).is_some_and(|v| !v.is_null()))
}

/// Power actions that need a reason on a protected server through Raptr Cloud.
const NEEDS_REASON: &[&str] = &[
    "start",
    "start_without_databases",
    "stop",
    "restart",
    "kill",
];

/// The longest reason, in characters.
const MAX_REASON: usize = 200;

impl Caller {
    /// What it may do; `None` for the owner, who may do everything.
    pub fn perms(&self) -> Option<&Perms> {
        match self {
            Caller::Owner => None,
            Caller::Link(link) => Some(&link.perms),
            #[cfg(test)]
            Caller::Granted(perms) => Some(perms),
        }
    }

    /// Whether this caller holds `permission` on server `id` (its group as `core` files
    /// it).
    pub fn allows_on(&self, core: &Core, permission: proto::Permission, id: &str) -> bool {
        let lookup = |id: &str| core.access_of(id);
        self.allows_with(permission, id, &lookup)
    }

    fn allows_with(&self, permission: proto::Permission, id: &str, lookup: Lookup) -> bool {
        match self.perms() {
            None => true,
            Some(perms) => {
                perms.machine.contains(&permission)
                    || perms.allows_on(permission, id, lookup(id).and_then(|t| t.group).as_deref())
            }
        }
    }

    /// The machine's own user, who may also pass any path on it.
    pub fn is_owner(&self) -> bool {
        matches!(self, Caller::Owner)
    }

    /// The owner, or a caller with `admin` machine-wide: trusted with what runs on the
    /// computer itself.
    pub fn is_machine_admin(&self) -> bool {
        self.perms()
            .is_none_or(|p| p.machine.contains(&proto::Permission::Admin))
    }

    /// At this computer (or signed in to it as its user), so `local_only` methods make
    /// sense. Raptr Cloud callers never are: "this computer" is never theirs.
    pub fn is_local(&self) -> bool {
        !matches!(self, Caller::Link(_))
    }

    /// Who this is, to tie what they start (an upload) to them.
    pub fn key(&self) -> String {
        match self {
            Caller::Owner => "owner".into(),
            Caller::Link(link) => format!("link:{}:{}", link.user, link.device),
            #[cfg(test)]
            Caller::Granted(perms) => format!("granted:{perms:?}"),
        }
    }

    /// Who this is and what it may do, for `hello`.
    pub fn info(&self) -> proto::CallerInfo {
        match self {
            Caller::Owner => proto::CallerInfo {
                kind: proto::CallerKind::Owner,
                perms: Perms::all().view(),
                role: None,
                name: None,
            },
            Caller::Link(link) => proto::CallerInfo {
                kind: proto::CallerKind::Link,
                perms: link.perms.view(),
                role: link.role.clone(),
                name: Some(link.name.clone()),
            },
            #[cfg(test)]
            Caller::Granted(perms) => proto::CallerInfo {
                kind: proto::CallerKind::Link,
                perms: perms.view(),
                role: None,
                name: None,
            },
        }
    }

    /// Whether this caller may be sent `event`, so callers see only what they may. A
    /// server's events need `status` on it (console lines `console.read`); events about
    /// no server need `status` somewhere, and the databases' `admin`. The Owner sees all;
    /// Raptr Cloud callers never see this computer's own business (its SSH machines, its
    /// Cloud link).
    pub fn may_see(&self, event: &proto::Event, lookup: Lookup) -> bool {
        use proto::Event as E;
        use proto::Permission as P;
        let Some(perms) = self.perms() else {
            return true;
        };
        if !self.is_local()
            && matches!(
                event,
                E::MachinesChanged | E::MachineOutput { .. } | E::LinkChanged
            )
        {
            return false;
        }
        match event {
            E::Lagged { .. } => true,
            E::DatabasesChanged
            | E::DbHostState { .. }
            | E::DbHostStats { .. }
            | E::DatabaseJob { .. }
            | E::DbAlert { .. } => perms.machine.contains(&P::Admin),
            // The server is gone, and its group with it: only callers who could see it
            // by its id (or every server) hear of it.
            E::ServerDeleted { id } => {
                perms.machine.contains(&P::Status)
                    || perms
                        .servers
                        .get(id)
                        .is_some_and(|p| p.contains(&P::Status))
            }
            E::Console { id, .. } => self.allows_with(P::ConsoleRead, id, lookup),
            _ => match event.server() {
                Some(id) => self.allows_with(P::Status, id, lookup),
                None => perms.anywhere(P::Status),
            },
        }
    }
}

/// The server a method acts on: its non-empty string `id` (every method that needs less
/// than `admin` and names a server calls it `id`; a test keeps it so).
fn server_param(params: &Value) -> Option<&str> {
    params
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// A trimmed reason, if one was given, or why it's refused (too long).
fn reason_of(reason: Option<&str>) -> Result<Option<String>, RpcError> {
    let Some(reason) = reason.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if reason.chars().count() > MAX_REASON {
        return Err(RpcError::params(format!(
            "keep the reason under {MAX_REASON} characters"
        )));
    }
    Ok(Some(reason.to_string()))
}

/// Refuses `method` unless `caller` may call it with `params`. A method not in the table
/// is refused too: nothing runs without a permission check. `local_only` methods are
/// refused to callers who aren't at this computer. Then (see the module docs, "Who
/// may"): `admin` needs it machine-wide; a method on a server (`id`) needs the
/// permission on that server; others need it anywhere. On a protected server, what
/// [`PROTECTED_ONLY`] lists needs `protected`, and a Raptr Cloud caller's power actions
/// need a reason. On a server that runs on the computer itself, changing what it runs
/// needs machine-wide `admin` ([`changes_what_runs`]).
fn authorize(
    caller: &Caller,
    method: &str,
    params: &Value,
    lookup: Lookup,
) -> Result<(), RpcError> {
    let Some(m) = proto::method_named(method) else {
        return Err(RpcError::new(
            RpcError::NO_METHOD,
            format!(
                "no method {method:?}; methods: {}",
                method_names().join(", ")
            ),
        ));
    };
    if m.local_only && !caller.is_local() {
        return Err(RpcError::new(
            RpcError::FORBIDDEN,
            format!("{method} works only at the computer itself, not through Raptr Cloud"),
        ));
    }
    let Some(perms) = caller.perms() else {
        return Ok(());
    };
    let needed = m.needs_permission();
    let refused = || {
        RpcError::new(
            RpcError::FORBIDDEN,
            format!(
                "you aren't allowed to do that ({method} needs the {} permission)",
                needed.name()
            ),
        )
    };
    if needed == proto::Permission::Admin {
        return if perms.machine.contains(&needed) {
            Ok(())
        } else {
            Err(refused())
        };
    }
    let Some(id) = server_param(params) else {
        return if perms.anywhere(needed) {
            Ok(())
        } else {
            Err(refused())
        };
    };
    let target = lookup(id).unwrap_or_default();
    if !perms.allows_on(needed, id, target.group.as_deref()) {
        return Err(refused());
    }
    if target.native
        && !perms.machine.contains(&proto::Permission::Admin)
        && changes_what_runs(method, needed, params)
    {
        return Err(RpcError::new(RpcError::FORBIDDEN, NATIVE_REFUSED));
    }
    if target.protected {
        let protected_only = PROTECTED_ONLY.contains(&method)
            || (method == "server_settings_set"
                && given(params, &["values", "java", "auto_update"]));
        if protected_only && !perms.protected {
            return Err(RpcError::new(
                RpcError::FORBIDDEN,
                "This server is protected: only owners and admins can do that.",
            ));
        }
        if NEEDS_REASON.contains(&method)
            && !caller.is_local()
            && reason_of(params.get("reason").and_then(Value::as_str))?.is_none()
        {
            return Err(RpcError::new(
                RpcError::REASON_REQUIRED,
                "This server is protected: say why you're doing this.",
            ));
        }
    }
    Ok(())
}

/// Runs a method for whoever the connection is for. Paths in errors are shown from the
/// data folder ("servers/smp/world"), not the person's home folder.
async fn call_as(
    ctx: &Ctx,
    caller: &Caller,
    actor: crate::storage::activity::Actor,
    method: &str,
    params: &Value,
) -> RpcResult {
    authorize(caller, method, params, &|id| ctx.core.access_of(id))?;
    let result =
        crate::storage::activity::acting_as(actor, dispatch(ctx, caller, method, params)).await;
    result.map_err(|mut e| {
        let mut root = ctx.core.paths().root().display().to_string();
        root.push(std::path::MAIN_SEPARATOR);
        e.message = e.message.replace(&root, "");
        e
    })
}

// The server ---------------------------------------------------------------------

/// The running control server. Dropping it stops listening and removes the socket.
pub struct Server {
    /// Dropping it tells the accept loop and the console watcher to end.
    _stop: watch::Sender<()>,
    endpoint: PathBuf,
    ctx: Arc<Ctx>,
    /// The data folder's lock, let go with the server.
    _lock: crate::server::FolderLock,
}

/// How many events a subscriber may fall behind before it's told it lagged.
const EVENT_BUFFER: usize = 4096;

/// A method call that failed, in this process (see [`Server::call`]).
#[derive(Debug, Clone)]
pub struct CallError {
    /// The JSON-RPC error code.
    pub code: i64,
    pub message: String,
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CallError {}

impl Server {
    /// Calls a method in this process, exactly as a client on the socket would (the
    /// desktop app's window uses this).
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
        call_as(
            &self.ctx,
            &Caller::Owner,
            crate::storage::activity::Actor::You,
            method,
            &params,
        )
        .await
        .map_err(|e| CallError {
            code: e.code,
            message: e.message,
        })
    }

    /// The engine's events from now on, as protocol events (what `subscribe` sends).
    /// Falling more than a few thousand behind yields `RecvError::Lagged`: re-read state.
    pub fn events(&self) -> broadcast::Receiver<proto::Event> {
        self.ctx.events.subscribe()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
        // The private folder a long data folder's socket was in (when it's empty).
        #[cfg(unix)]
        if let Some(folder) = self.endpoint.parent()
            && folder != self.ctx.core.paths().root()
        {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

/// Something the owner does on request, like showing its window.
pub type Hook = Arc<dyn Fn() + Send + Sync>;

/// An engine another app started for itself (`raptr serve --guest swoop`): it owns the
/// data folder only until the Raptr app opens, then hands its servers over (`handoff`).
#[derive(Clone)]
pub struct Guest {
    /// The app that started it, shown in `hello` ("swoop").
    pub name: String,
    /// Called once the servers are stopped and noted: the engine should let go of the
    /// folder (drop its [`Server`]) and exit.
    pub on_handoff: Hook,
}

impl Server {
    /// Serves `core` on the data folder's control endpoint. Fails with
    /// [`StartError::AlreadyRunning`] when another live owner answers there.
    /// `on_show` handles `show_window` (the app brings its window forward).
    pub fn start(core: &Core, on_show: Option<Hook>) -> Result<Server, StartError> {
        Self::start_as(core, on_show, None)
    }

    /// [`Self::start`] for a guest engine: it answers `handoff` (see [`Guest`]).
    pub fn start_guest(core: &Core, guest: Guest) -> Result<Server, StartError> {
        Self::start_as(core, None, Some(guest))
    }

    fn start_as(
        core: &Core,
        on_show: Option<Hook>,
        guest: Option<Guest>,
    ) -> Result<Server, StartError> {
        // The lock first: a second owner is refused even if it races this one to the
        // endpoint.
        let lock = core.lock_data_folder().map_err(|e| match e {
            crate::server::LockError::Held => StartError::AlreadyRunning,
            crate::server::LockError::Failed(why) => StartError::Lock(why),
        })?;
        let listener = bind(core.paths())?;
        // This process owns the data folder now: it alone runs the playit agent, the
        // schedules and the other background jobs.
        core.start_owner_jobs();
        let (stop_tx, stop) = watch::channel(());
        let consoles = Arc::new(Consoles::default());
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let ctx = Arc::new_cyclic(|me| Ctx {
            core: core.clone(),
            consoles: consoles.clone(),
            events: events.clone(),
            token: listener.token.clone(),
            on_show,
            guest,
            uploads: Arc::default(),
            link: crate::integrations::link::Link::new(core, Remote(me.clone())),
        });
        core.set_event_tap(Some(event_tap(&consoles, events)));
        drop(core.spawn(accept_loop(listener.inner, ctx.clone(), stop)));
        drop(core.spawn(sweep_uploads(Arc::downgrade(&ctx))));
        // Raptr Cloud, when this machine is linked: only the owner keeps the connection.
        ctx.link.refresh();
        // Refresh each server's CLAUDE.md, unless someone edited it.
        for server in core.servers() {
            if let Some(recipe) = core.recipe(&server.config.recipe) {
                let _ = crate::integrations::agent_guide::write_guide(
                    core.paths(),
                    &server.config,
                    &recipe,
                );
            }
        }
        Ok(Server {
            _stop: stop_tx,
            endpoint: listener.endpoint,
            ctx,
            _lock: lock,
        })
    }
}

struct Bound {
    #[cfg(unix)]
    inner: std::os::unix::net::UnixListener,
    #[cfg(not(unix))]
    inner: std::net::TcpListener,
    endpoint: PathBuf,
    token: Option<String>,
}

#[cfg(unix)]
fn bind(paths: &Paths) -> Result<Bound, StartError> {
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::{UnixListener, UnixStream};

    let io = |e: std::io::Error| StartError::Io(e.to_string());
    std::fs::create_dir_all(paths.root()).map_err(io)?;
    let path = socket_path(paths);
    socket_folder(paths, &path).map_err(|e| StartError::Io(e.to_string()))?;
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return Err(StartError::AlreadyRunning);
        }
        // Left over from a crash: nobody is listening.
        std::fs::remove_file(&path).map_err(io)?;
    }
    let listener = UnixListener::bind(&path).map_err(io)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(io)?;
    listener.set_nonblocking(true).map_err(io)?;
    Ok(Bound {
        inner: listener,
        endpoint: path,
        token: None,
    })
}

#[cfg(not(unix))]
fn bind(paths: &Paths) -> Result<Bound, StartError> {
    let io = |e: std::io::Error| StartError::Io(e.to_string());
    std::fs::create_dir_all(paths.root()).map_err(io)?;
    if Client::connect(paths).is_ok() {
        return Err(StartError::AlreadyRunning);
    }
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(io)?;
    listener.set_nonblocking(true).map_err(io)?;
    let port = listener.local_addr().map_err(io)?.port();
    let token = random_token();
    let endpoint = paths.root().join(ENDPOINT_FILE);
    let body = json!({ "port": port, "token": token, "pid": std::process::id() });
    // The data folder is normally in the user's own profile, which other users can't
    // read. Elsewhere (RAPTR_HOME), the token's file is made readable by this user only.
    // (Before the token is in it.)
    let tmp = endpoint.with_extension("json.tmp");
    std::fs::write(&tmp, "").map_err(io)?;
    if !paths.in_user_profile() {
        only_this_user(&tmp).map_err(io)?;
    }
    std::fs::write(&tmp, body.to_string()).map_err(io)?;
    std::fs::rename(&tmp, &endpoint).map_err(io)?;
    Ok(Bound {
        inner: listener,
        endpoint,
        token: Some(token),
    })
}

/// Takes away everyone's access to `file` but this user's (Windows' `icacls`).
#[cfg(not(unix))]
fn only_this_user(file: &std::path::Path) -> std::io::Result<()> {
    let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(name)) if !domain.is_empty() => format!("{domain}\\{name}"),
        (_, Ok(name)) => name,
        _ => return Err(std::io::Error::other("couldn't tell who you are")),
    };
    let mut icacls = std::process::Command::new("icacls");
    icacls
        .arg(file)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("{user}:F"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut icacls, 0x0800_0000);
    if icacls.status()?.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(
            "couldn't make control.json private (icacls failed)",
        ))
    }
}

/// 256 bits from the system's secure random number source, as hex.
#[cfg_attr(unix, allow(dead_code))]
fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    hex::encode(bytes)
}

/// Whether `given` is `token`, compared in constant time: how long it takes says
/// nothing about how much of it was right.
fn token_matches(given: Option<&str>, token: &str) -> bool {
    let given = given.unwrap_or_default().as_bytes();
    let token = token.as_bytes();
    // Every byte is looked at, whatever differs first; the length is no secret.
    let differs = given
        .iter()
        .zip(token)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    given.len() == token.len() && std::hint::black_box(differs) == 0
}

/// The longest socket path that works everywhere: macOS allows 104 bytes, Linux 108.
#[cfg(unix)]
const MAX_SOCKET_PATH: usize = 100;

/// Where the socket is: `<data>/control.sock`, or, when that path is too long for a
/// socket, `control.sock` in a folder only this user can open, in `$XDG_RUNTIME_DIR`
/// (or `/tmp`), named by a hash of the data folder so every client finds it.
#[cfg(unix)]
fn socket_path(paths: &Paths) -> PathBuf {
    let path = paths.root().join(SOCKET_FILE);
    if path.as_os_str().len() <= MAX_SOCKET_PATH {
        return path;
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    short_socket_dir(paths.root(), runtime.as_deref()).join(SOCKET_FILE)
}

/// [`socket_path`]'s folder for a data folder whose own path is too long.
#[cfg(unix)]
fn short_socket_dir(root: &std::path::Path, runtime_dir: Option<&std::path::Path>) -> PathBuf {
    use sha2::{Digest as _, Sha256};
    // The same folder however the data folder was named (a relative path, a symlink).
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let name: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
    let base = runtime_dir
        .filter(|d| d.is_absolute() && d.is_dir())
        .map(std::path::Path::to_path_buf)
        .filter(|d| d.as_os_str().len() + 40 <= MAX_SOCKET_PATH)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join(format!("raptr-{name}"))
}

/// Makes the socket's folder when it isn't the data folder, and checks it's this
/// user's own and closed to others (`/tmp` is shared with every user).
#[cfg(unix)]
fn socket_folder(paths: &Paths, socket: &std::path::Path) -> crate::Result<()> {
    match socket.parent() {
        Some(folder) if folder != paths.root() => {
            crate::storage::paths::private_folder(folder, paths.root())
        }
        _ => Ok(()),
    }
}

#[cfg(unix)]
async fn accept_loop(
    listener: std::os::unix::net::UnixListener,
    ctx: Arc<Ctx>,
    mut stop: watch::Receiver<()>,
) {
    let listener = match tokio::net::UnixListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("control socket: {e}");
            return;
        }
    };
    loop {
        tokio::select! {
            _ = stop.changed() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => { tokio::spawn(connection(stream, ctx.clone())); }
                Err(e) => {
                    tracing::warn!("control socket: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
}

#[cfg(not(unix))]
async fn accept_loop(
    listener: std::net::TcpListener,
    ctx: Arc<Ctx>,
    mut stop: watch::Receiver<()>,
) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("control socket: {e}");
            return;
        }
    };
    loop {
        tokio::select! {
            _ = stop.changed() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => { tokio::spawn(connection(stream, ctx.clone())); }
                Err(e) => {
                    tracing::warn!("control socket: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
}

struct Ctx {
    core: Core,
    consoles: Arc<Consoles>,
    /// Every event, for subscribers.
    events: broadcast::Sender<proto::Event>,
    token: Option<String>,
    on_show: Option<Hook>,
    /// Set for a guest engine, which hands over to the app (`handoff`).
    guest: Option<Guest>,
    /// Chunked uploads in progress.
    uploads: Arc<crate::storage::files::upload::Uploads>,
    /// Raptr Cloud: pairing, and the connection while linked.
    link: crate::integrations::link::Link,
}

/// Drops idle uploads every minute, until the server is gone.
async fn sweep_uploads(ctx: std::sync::Weak<Ctx>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let Some(ctx) = ctx.upgrade() else { return };
        let (uploads, paths) = (ctx.uploads.clone(), ctx.core.paths().clone());
        drop(ctx);
        let _ = tokio::task::spawn_blocking(move || uploads.sweep(&paths)).await;
    }
}

/// One connection's state.
struct Conn {
    authed: bool,
    /// Who's calling, which decides what they may do.
    caller: Caller,
    /// Who the connection's requests are for, from `hello`'s `client`.
    actor: crate::storage::activity::Actor,
    /// Lines to write: replies, and events once it subscribed.
    out: mpsc::Sender<Vec<u8>>,
    subscription: Option<tokio::task::JoinHandle<()>>,
    /// What it subscribed to, to start again when its caller changes.
    filter: Option<proto::Subscribe>,
}

/// Answers one client's requests, one at a time, until it hangs up; after `subscribe`,
/// its events go out on the same connection between replies.
async fn connection<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(stream: S, ctx: Arc<Ctx>) {
    let (read, mut write) = tokio::io::split(stream);
    let (out, mut lines) = mpsc::channel::<Vec<u8>>(256);
    let writer = tokio::spawn(async move {
        while let Some(line) = lines.recv().await {
            if write.write_all(&line).await.is_err() {
                return;
            }
        }
    });
    let mut reader = tokio::io::BufReader::new(read);
    let mut conn = Conn {
        authed: ctx.token.is_none(),
        caller: Caller::Owner,
        actor: crate::storage::activity::Actor::You,
        out,
        subscription: None,
        filter: None,
    };
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let n = match (&mut reader)
            .take(MAX_LINE)
            .read_until(b'\n', &mut buf)
            .await
        {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let too_big = n as u64 >= MAX_LINE && buf.last() != Some(&b'\n');
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let response = if too_big {
            reply(
                Value::Null,
                Err(RpcError::new(
                    RpcError::INVALID_REQUEST,
                    "request too large",
                )),
            )
        } else {
            handle_line(&buf, &ctx, &mut conn).await
        };
        if conn.out.send(line_of(&response)).await.is_err() || too_big {
            break;
        }
    }
    if let Some(subscription) = conn.subscription.take() {
        subscription.abort();
    }
    drop(conn);
    let _ = writer.await;
}

/// A JSON value as one line.
fn line_of(value: &Value) -> Vec<u8> {
    let mut out = value.to_string().into_bytes();
    out.push(b'\n');
    out
}

/// Sends `ctx`'s events that `filter` wants down `out` as `event` notifications, until
/// the connection closes. Chatty events are dropped while the connection is backed up;
/// falling behind the broadcast sends a `lagged` event.
async fn forward(
    mut events: broadcast::Receiver<proto::Event>,
    filter: proto::Subscribe,
    caller: Caller,
    core: Core,
    out: mpsc::Sender<Vec<u8>>,
) {
    let lookup = |id: &str| core.access_of(id);
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            Err(broadcast::error::RecvError::Lagged(missed)) => proto::Event::Lagged { missed },
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if !filter.wants(&event) || !caller.may_see(&event, &lookup) {
            continue;
        }
        let chatty = event.is_chatty();
        let line = line_of(&json!({ "jsonrpc": "2.0", "method": "event", "params": event }));
        if chatty {
            if let Err(mpsc::error::TrySendError::Closed(_)) = out.try_send(line) {
                return;
            }
        } else if out.send(line).await.is_err() {
            return;
        }
    }
}

fn reply(id: Value, result: RpcResult) -> Value {
    match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(e) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": e.code, "message": e.message },
        }),
    }
}

/// A request line split into its `id`, `method` and `params` (an object), or the error
/// reply to send for it.
pub(crate) fn parse_request(line: &[u8]) -> Result<(Value, String, Value), Value> {
    let request: Value = match serde_json::from_slice(line) {
        Ok(v) => v,
        Err(e) => {
            return Err(reply(
                Value::Null,
                Err(RpcError::new(RpcError::PARSE, format!("not JSON: {e}"))),
            ));
        }
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Err(reply(
            id,
            Err(RpcError::new(
                RpcError::INVALID_REQUEST,
                "missing \"method\"",
            )),
        ));
    };
    let params = match request.get("params") {
        None | Some(Value::Null) => Value::Object(Default::default()),
        Some(p @ Value::Object(_)) => p.clone(),
        Some(_) => {
            return Err(reply(
                id,
                Err(RpcError::params("\"params\" must be an object")),
            ));
        }
    };
    Ok((id, method.to_string(), params))
}

async fn handle_line(line: &[u8], ctx: &Ctx, conn: &mut Conn) -> Value {
    let (id, method, params) = match parse_request(line) {
        Ok(request) => request,
        Err(reply) => return reply,
    };
    let method = method.as_str();
    let mut params = params;
    if method == "hello" {
        let client = params
            .as_object_mut()
            .and_then(|fields| fields.remove("client"));
        // A Raptr Cloud session is credited to its user and device, whatever it says.
        if conn.caller.is_local() {
            conn.actor =
                crate::storage::activity::Actor::of_client(client.as_ref().and_then(Value::as_str));
        }
        // A connection that's already signed in may say hello again without the token
        // (`raptr proxy` on Windows says the first hello for its client).
        if let Some(token) = &ctx.token
            && !conn.authed
        {
            if !token_matches(params.get("token").and_then(Value::as_str), token) {
                return reply(
                    id,
                    Err(RpcError::new(RpcError::UNAUTHORIZED, "wrong token")),
                );
            }
            conn.authed = true;
        }
    } else if !conn.authed {
        return reply(
            id,
            Err(RpcError::new(
                RpcError::UNAUTHORIZED,
                "say hello with the token first",
            )),
        );
    }
    // The token is the connection's, not the method's.
    if let Some(fields) = params.as_object_mut() {
        fields.remove("token");
    }
    if let Err(e) = authorize(&conn.caller, method, &params, &|id| ctx.core.access_of(id)) {
        return reply(id, Err(e));
    }
    if method == "subscribe" {
        let result = methods::parse::<proto::Subscribe>(&params).map(|filter| {
            conn.filter = Some(filter.clone());
            subscribe(ctx, conn, filter);
            json!(proto::Subscribed {
                subscribed: true,
                method: "event".into(),
            })
        });
        return reply(id, result);
    }
    if method == "unsubscribe" {
        let result = methods::parse::<proto::NoParams>(&params).map(|_| {
            if let Some(old) = conn.subscription.take() {
                old.abort();
            }
            conn.filter = None;
            json!(proto::Subscribed {
                subscribed: false,
                method: "event".into(),
            })
        });
        return reply(id, result);
    }
    reply(
        id,
        call_as(ctx, &conn.caller, conn.actor.clone(), method, &params).await,
    )
}

/// Starts (or restarts) `conn`'s subscription to the events `filter` wants.
fn subscribe(ctx: &Ctx, conn: &mut Conn, filter: proto::Subscribe) {
    if let Some(old) = conn.subscription.take() {
        old.abort();
    }
    conn.subscription = Some(tokio::spawn(forward(
        ctx.events.subscribe(),
        filter,
        conn.caller.clone(),
        ctx.core.clone(),
        conn.out.clone(),
    )));
}

// Sessions from elsewhere ---------------------------------------------------------

/// A handle on the control server for sessions that don't come through its socket (Raptr
/// Cloud's). It doesn't keep the server alive.
#[derive(Clone)]
pub(crate) struct Remote(std::sync::Weak<Ctx>);

impl Remote {
    /// A session for `caller`, as if it were a connection on the socket: its replies and
    /// events go to `out`, one line each. `None` once the server is gone.
    pub(crate) fn session(
        &self,
        caller: Caller,
        actor: crate::storage::activity::Actor,
        out: mpsc::Sender<Vec<u8>>,
    ) -> Option<RemoteSession> {
        self.0.upgrade()?;
        Some(RemoteSession {
            conn: Conn {
                authed: true,
                caller,
                actor,
                out,
                subscription: None,
                filter: None,
            },
            ctx: self.0.clone(),
            subscribed: Arc::default(),
        })
    }

    /// Tells subscribers.
    pub(crate) fn emit(&self, event: proto::Event) {
        if let Some(ctx) = self.0.upgrade() {
            let _ = ctx.events.send(event);
        }
    }
}

/// One session from elsewhere: requests in, replies and events out. It doesn't keep the
/// server alive: once the server is gone, it answers nothing.
pub(crate) struct RemoteSession {
    conn: Conn,
    ctx: std::sync::Weak<Ctx>,
    subscribed: Arc<std::sync::atomic::AtomicBool>,
}

impl RemoteSession {
    /// Answers one request line; the reply goes out after any events before it. False
    /// once nobody reads the session's lines.
    pub(crate) async fn handle(&mut self, line: &[u8]) -> bool {
        let Some(ctx) = self.ctx.upgrade() else {
            return false;
        };
        let response = handle_line(line, &ctx, &mut self.conn).await;
        drop(ctx);
        self.subscribed.store(
            self.conn.subscription.is_some(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.conn.out.send(line_of(&response)).await.is_ok()
    }

    /// Whether it's subscribed to events now (a session that is never sits idle).
    pub(crate) fn subscribed(&self) -> Arc<std::sync::atomic::AtomicBool> {
        self.subscribed.clone()
    }

    /// Who it's for from now on (a renewed token), its events filtered anew.
    pub(crate) fn set_caller(&mut self, caller: Caller, actor: crate::storage::activity::Actor) {
        if caller == self.conn.caller && actor == self.conn.actor {
            return;
        }
        self.conn.caller = caller;
        self.conn.actor = actor;
        if let Some(filter) = self.conn.filter.clone()
            && self.conn.subscription.is_some()
            && let Some(ctx) = self.ctx.upgrade()
        {
            subscribe(&ctx, &mut self.conn, filter);
        }
    }
}

impl Drop for RemoteSession {
    fn drop(&mut self) {
        if let Some(subscription) = self.conn.subscription.take() {
            subscription.abort();
        }
    }
}

// Params --------------------------------------------------------------------------

// Console capture ------------------------------------------------------------------

// The client ---------------------------------------------------------------------

#[cfg(test)]
mod perms_tests;
#[cfg(test)]
mod tests;
