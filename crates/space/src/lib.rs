//! What development left on this disk: Reclaim's catalog of dev data (package caches,
//! Xcode and simulators, Android, toolchains, test browsers, editor caches, local AI
//! models, container disks), its sizes, and (from phase R2) safe cleanup into the
//! system Trash.
//!
//! Reading only, in this phase: [`catalog`] resolves the targets for a machine
//! ([`Env`]), [`scan`] splits their folders into items and measures them in parallel,
//! and [`disk`] reports the volume holding the home folder.

pub mod catalog;
pub mod disk;
pub mod env;
pub mod model;
pub mod scan;
pub mod size;

pub use catalog::catalog;
pub use env::{Env, Os};
pub use model::{
    Class, Disk, Group, Handoff, Item, ItemSpec, Measure, SpaceReport, Target, TargetReport, Unit,
};
pub use scan::{scan, ScanOptions};
