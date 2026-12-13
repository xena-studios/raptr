//! The parameters and results of the Raptr Cloud (Link) methods: linking this machine to
//! an account, its state, and unlinking. They're all `local_only`: only someone at this
//! computer links or unlinks it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Start linking this machine to Raptr Cloud: returns a code to enter in the app.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkStart {
    /// The Cloud to link to; default https://api.raptr.dev (or RAPTR_CLOUD_URL).
    #[serde(default)]
    pub cloud_url: Option<String>,
    /// The machine's name in Raptr Cloud; default its host name.
    #[serde(default)]
    pub name: Option<String>,
}

/// This machine's link to Raptr Cloud.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LinkStatus {
    /// not_linked, pairing or linked.
    pub state: String,
    /// While pairing: the code to enter in the app (ABCD-EFGH).
    pub code: Option<String>,
    /// While pairing: the page that claims the code (also good as a QR code).
    pub url: Option<String>,
    /// While pairing: when the code stops working (unix seconds).
    pub expires_at: Option<i64>,
    /// The Cloud it's linked (or linking) to.
    pub cloud_url: Option<String>,
    /// Its id in Raptr Cloud, once linked.
    pub machine_id: Option<String>,
    /// Once linked: off (the cloud_link setting), connecting, connected or offline.
    pub connection: Option<String>,
    /// Sessions open through Raptr Cloud now.
    pub sessions: u32,
    /// What went wrong last (a code that expired, a connection that failed).
    pub error: Option<String>,
}
