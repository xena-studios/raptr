//! What kinds of server exist and how to make one: eggs (`egg/`, the one format), the
//! recipes the engine runs compiled from them, the server library, presets, the version
//! providers behind `native:` blocks, and the config file rules applied before a start.

pub mod configfile;
pub mod detect;
pub mod egg;
pub mod library;
pub mod presets;
pub mod providers;
pub mod recipe;
