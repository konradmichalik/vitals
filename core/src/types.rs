//! JSON contract types (`vitals --json`). This is the
//! interface the menubar app and other consumers rely on, so any breaking
//! change to a field must bump [`SCHEMA_VERSION`].

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 4;

/// What `vitals --json` and the menubar app read. Built around one
/// question: which group is eating memory right now, and is it growing?
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VitalsReport {
    pub schema_version: u32,
    pub timestamp: String,
    /// False for the cheap background poll, which skips `docker stats`,
    /// `ddev list` and `tmutil` — so `checks` is `None` and container
    /// groups carry no per-project parts.
    pub detailed: bool,
    pub memory: MemoryInfo,
    /// Largest first. Groups under [`crate::groups::FOLD_BELOW_BYTES`]
    /// are folded into one `other` group.
    pub groups: Vec<Group>,
    /// How many seconds of recorded history back `Group::growth_bytes`.
    /// Growth stays `None` until there is at least a minute of it.
    pub history_seconds: u64,
    /// Alerts: memory pressure and group growth. The only findings that
    /// may interrupt with a notification.
    pub findings: Vec<Finding>,
    /// Silent checks, shown as one line in the dropdown and never
    /// notified. `None` when `detailed` is false.
    pub checks: Option<Vec<Finding>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PressureLevel {
    Normal,
    Warn,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    /// macOS's own scarcity signal. High "used" is normal on macOS (free
    /// RAM doubles as file cache), so this, not a percentage, decides.
    pub pressure_level: PressureLevel,
    pub total_bytes: u64,
    /// active + wired + compressed, what Activity Monitor calls used.
    pub used_bytes: u64,
    pub compressor_bytes: u64,
    pub swap_used_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupKind {
    /// The container VM (OrbStack, Docker Desktop) with DDEV inside it.
    Containers,
    Ide,
    /// One Claude Code CLI session with everything it spawned.
    Agent,
    Browser,
    App,
    /// Processes owned by no app: kernel, daemons, XPC services.
    System,
}

/// The units the dropdown lists: an app with all its helpers, one agent
/// session with its child processes, the container VM.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// Stable across polls (`containers`, `app:PhpStorm`, `agent:40078`),
    /// so history can follow a group over time.
    pub id: String,
    pub kind: GroupKind,
    pub name: String,
    pub detail: Option<String>,
    /// Physical footprint summed over the group's processes.
    pub footprint_bytes: u64,
    /// Change over the last 10 minutes, `None` without enough history.
    pub growth_bytes: Option<i64>,
    pub process_count: u32,
    pub action: Option<GroupAction>,
    /// What the group is made of: the largest processes, or per-project
    /// container memory in a detailed report.
    pub parts: Vec<GroupPart>,
}

/// One `vitals --fix` invocation the dropdown can offer for a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupAction {
    pub action: String,
    pub target: Option<String>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupPart {
    pub name: String,
    pub footprint_bytes: u64,
    pub action: Option<GroupAction>,
}

/// What `vitals --last` and the app show after a session ended without a
/// clean exit — the closest thing to "what was happening when it froze".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostMortem {
    /// RFC 3339 time of the last sample before the session ended.
    pub ended_at: String,
    pub pressure_level: PressureLevel,
    /// How much history before `ended_at` the growth figures cover.
    pub window_seconds: u64,
    /// Groups that grew in that window, largest growth first.
    pub grew: Vec<GroupGrowth>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupGrowth {
    pub name: String,
    pub footprint_bytes: u64,
    pub growth_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeMachineInfo {
    pub running: bool,
    pub phase: Option<String>,
    pub changed_item_count: Option<u64>,
    pub exclusions: Vec<TmExclusion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TmExclusion {
    pub path: String,
    pub excluded: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DdevInfo {
    pub running: Vec<String>,
    pub problems: Vec<String>,
    pub paused_count: u32,
    pub stopped_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub cpu_percent: f64,
    pub mem_bytes: u64,
    /// True for any DDEV-managed container, including its shared,
    /// not-project-specific infrastructure (router, ssh-agent). Separate
    /// from `ddev_project`: DDEV's own shared containers carry the
    /// `com.ddev.platform` label but an empty `com.ddev.site-name`.
    pub ddev_managed: bool,
    pub ddev_project: Option<String>,
    pub compose_project: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeSession {
    pub pid: u32,
    pub etime_seconds: u64,
    pub cpu_percent: f64,
    pub rss_bytes: u64,
    pub kind: String,
    pub version: String,
    /// Distinguishes sessions from each other by project — every session
    /// on a machine typically shares the same `version`, so that alone
    /// doesn't tell parallel sessions apart the way this does.
    pub working_directory: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgent {
    pub pid: u32,
    pub etime_seconds: u64,
    pub ide_version: String,
    pub orphaned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warn,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub rule: String,
    pub severity: Severity,
    pub message: String,
    pub actions: Vec<String>,
    /// The group this finding is about, so the app can open it. Several
    /// `group_growth` findings can fire at once, one per group.
    pub group: Option<String>,
}
