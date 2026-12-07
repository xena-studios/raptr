//! What kinds of server exist and how to make one: recipes (TOML), Pterodactyl eggs,
//! the built-in server library, the version providers behind recipes, and the config
//! file rules both of them apply before a start.

pub mod configfile;
pub mod detect;
pub mod eggs;
pub mod library;
pub mod presets;
pub mod providers;
pub mod recipe;
