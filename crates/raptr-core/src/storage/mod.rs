//! Everything Raptr keeps on disk: the data folder layout, each server's
//! `raptr.toml`, its files and trash, backups, the activity log and app settings.

pub mod activity;
pub mod backup;
pub mod files;
pub mod paths;
pub mod settings;
pub mod store;
pub mod trash;
