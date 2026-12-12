//! vitals-core: probes, grouping, history and rules behind the `vitals`
//! CLI and the menubar app.
//!
//! macOS-only at runtime: probes shell out to `top`, `ps`, `sysctl`,
//! `vm_stat`, `tmutil`, `ddev` and `docker`.

pub mod actions;
pub mod classify;
pub mod config;
pub mod error;
pub mod groups;
pub mod history;
pub mod probes;
pub mod report;
pub mod rules;
pub mod types;

pub use error::VitalsError;
