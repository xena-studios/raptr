//! The parameters and results of the GitHub sign-in methods: this machine's token for
//! blueprints and plugins in private repos.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Sign this machine in to GitHub.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitHubConnect {
    /// A personal access token that may read the repos (Contents and Actions, read-only).
    /// It's kept on this machine, and never shown again. (Not `token`: that's the control
    /// API's own.)
    pub access_token: String,
}

/// This machine's GitHub sign-in. The token itself is never returned.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GitHubStatus {
    /// The machine's name.
    pub machine: String,
    /// Raptr has a sign-in saved here.
    pub connected: bool,
    /// The GitHub account it's for.
    pub login: Option<String>,
    /// When the token stops working (RFC 3339), when it does.
    pub expires: Option<String>,
    /// It has stopped working.
    pub expired: bool,
    /// The token can also change repos: a read-only one is safer.
    pub can_write: bool,
    /// Not saved in Raptr, but there's a token in its environment or the gh command's
    /// sign-in, which it uses.
    pub other_token: bool,
}
