//! Everything Raptr keeps on disk: the data folder layout, each server's
//! settings, its files and trash, backups, the activity log and app settings.

pub mod activity;
pub mod backup;
pub mod files;
pub mod location;
pub mod paths;
pub mod settings;
pub mod store;
pub mod trash;
pub mod version;

#[cfg(test)]
mod fixture_tests;
