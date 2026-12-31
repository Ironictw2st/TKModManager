//! TK Mod Manager core: everything except the GUI. The Qt app (`crates/app`) drives these
//! modules; long-running calls (network, hashing, pack scans) are blocking and meant to run on
//! worker threads.

pub mod archive;
pub mod cli;
pub mod conflicts;
pub mod context;
pub mod coop;
pub mod dll;
pub mod empty_vp8;
pub mod fmt;
pub mod fingerprint;
pub mod groups;
pub mod hash;
pub mod history;
pub mod i18n;
pub mod json_store;
pub mod launch;
pub mod logs;
pub mod meta;
pub mod modlist;
pub mod nexus;
pub mod ops;
pub mod options_pack;
pub mod pack_health;
pub mod packs;
pub mod paths;
pub mod profile_ops;
pub mod profiles;
pub mod repair;
pub mod crash_dump;
pub mod report;
pub mod se_config;
pub mod se_scan;
pub mod settings;
pub mod status;
pub mod steam_ugc;
pub mod steam_acf;
pub mod sync;
pub mod tkfa;
pub mod update;
pub mod winproc;
pub mod workshop;

pub use context::{AppContext, Ctx};
