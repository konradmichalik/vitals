//! One pass from probes to the finished report: read memory and the
//! process table, fold processes into groups, measure each group's growth
//! against the recorded history, then evaluate alerts (and, in a detailed
//! report, the silent checks).

use std::collections::BTreeMap;
use std::path::Path;

use crate::config::Config;
use crate::error::VitalsError;
use crate::groups::{self, Context};
use crate::history::{self, Sample};
use crate::probes::processes::ProcessEntry;
use crate::{classify, probes, rules, types};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Memory, processes and footprints only: what the app polls every
    /// few seconds in the background.
    Light,
    /// Adds `docker stats`, `ddev list` and `tmutil` — seconds, not
    /// milliseconds, so only when someone is looking (dropdown open, CLI).
    Detailed,
}

/// `history_path` is where samples are read from and appended to; `None`
/// collects without touching history, so growth stays unknown.
pub fn collect(
    config: &Config,
    mode: Mode,
    history_path: Option<&Path>,
) -> Result<types::VitalsReport, VitalsError> {
    let memory = memory()?;
    let processes = probes::processes::list()?;
    // A failing `top` costs precision, not the report: grouping falls
    // back to RSS.
    let footprints = probes::footprint::read().unwrap_or_default();
    let sessions = claude_sessions(&processes);
    let acp_agents = classify::acp_agents(&processes, &config.ide.retired_versions);

    let detail = match mode {
        Mode::Light => None,
        Mode::Detailed => Some(Detail::collect(config)?),
    };

    let mut groups = groups::build(
        &processes,
        &Context {
            footprints: &footprints,
            sessions: &sessions,
            acp_agents: &acp_agents,
            ddev: detail.as_ref().map(|d| &d.ddev),
            containers: detail.as_ref().map(|d| d.containers.as_slice()),
        },
    );

    let now = history::now();
    let history_seconds = match history_path {
        Some(path) => apply_history(path, now, memory.pressure_level, &mut groups),
        None => 0,
    };

    let mut report = types::VitalsReport {
        schema_version: types::SCHEMA_VERSION,
        timestamp: history::rfc3339(now),
        detailed: detail.is_some(),
        memory,
        groups,
        history_seconds,
        findings: Vec::new(),
        checks: None,
    };
    report.findings = rules::alerts(&report, config);
    report.checks = detail
        .as_ref()
        .map(|d| rules::checks(&d.time_machine, &d.ddev, &acp_agents, config));
    Ok(report)
}

/// Just the macOS pressure level — one `sysctl`, cheap enough for the
/// app to poll every couple of seconds between full collections.
pub fn pressure_level() -> Result<types::PressureLevel, VitalsError> {
    probes::memory::pressure_level()
}

fn memory() -> Result<types::MemoryInfo, VitalsError> {
    let vm_stat = probes::vm_stat::read()?;
    Ok(types::MemoryInfo {
        pressure_level: probes::memory::pressure_level()?,
        total_bytes: probes::memory::total_bytes()?,
        used_bytes: vm_stat.used_bytes(),
        compressor_bytes: vm_stat.compressor_bytes(),
        swap_used_bytes: probes::swap::read()?.used_bytes,
    })
}

struct Detail {
    time_machine: types::TimeMachineInfo,
    ddev: types::DdevInfo,
    containers: Vec<types::DockerContainer>,
}

impl Detail {
    fn collect(config: &Config) -> Result<Self, VitalsError> {
        let tm_status = probes::time_machine::status()?;
        Ok(Detail {
            time_machine: types::TimeMachineInfo {
                running: tm_status.running,
                phase: tm_status.phase,
                changed_item_count: tm_status.changed_item_count,
                exclusions: probes::time_machine::check_exclusions(
                    &config.watch.timemachine_exclusions,
                )?,
            },
            ddev: probes::ddev::summarize(&probes::ddev::list()?),
            containers: probes::docker::list()?,
        })
    }
}

/// Fills in `growth_bytes` from the stored samples, then stores this one.
/// Returns how many seconds of history the growth figures rest on. A
/// history file that can't be written costs growth on the next call, not
/// this report.
fn apply_history(
    path: &Path,
    now: i64,
    pressure: types::PressureLevel,
    groups: &mut [types::Group],
) -> u64 {
    let mut history = history::load(path);
    let sample = Sample::from_groups(now, pressure, groups);
    let (growth, basis) = history.growth(&sample);
    set_growth(groups, &growth, basis);
    history.record(sample);
    let _ = history::save(path, &history);
    basis
}

fn set_growth(groups: &mut [types::Group], growth: &BTreeMap<String, i64>, basis: u64) {
    if (basis as i64) < history::MIN_GROWTH_BASIS_SECONDS {
        return;
    }
    for group in groups {
        group.growth_bytes = growth.get(&group.id).copied();
    }
}

/// `classify::claude_session_candidates` can only narrow by display name
/// (real CLI sessions and PhpStorm ACP agents both show `comm ==
/// "claude"`) — confirming each candidate and getting its working
/// directory needs a process lookup, which belongs here with the other
/// I/O, not in the pure `classify` module.
fn claude_sessions(processes: &[ProcessEntry]) -> Vec<types::ClaudeSession> {
    classify::claude_session_candidates(processes)
        .into_iter()
        .filter_map(|process| {
            let info = probes::claude_cli::resolve(process.pid)?;
            Some(types::ClaudeSession {
                pid: process.pid,
                etime_seconds: process.etime_seconds,
                cpu_percent: process.cpu_percent,
                rss_bytes: process.rss_bytes,
                kind: "cli".to_string(),
                version: info.version,
                working_directory: info.working_directory,
            })
        })
        .collect()
}

/// For actions that need to re-find PIDs at the moment they run, rather
/// than trust a report that may be minutes old.
pub fn orphaned_acp_agent_pids(config: &Config) -> Result<Vec<u32>, VitalsError> {
    let processes = probes::processes::list()?;
    Ok(
        classify::acp_agents(&processes, &config.ide.retired_versions)
            .into_iter()
            .filter(|agent| agent.orphaned)
            .map(|agent| agent.pid)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Group, GroupKind};

    fn group(id: &str) -> Group {
        Group {
            id: id.to_string(),
            kind: GroupKind::App,
            name: id.to_string(),
            detail: None,
            footprint_bytes: 0,
            growth_bytes: None,
            process_count: 1,
            action: None,
            parts: Vec::new(),
        }
    }

    #[test]
    fn growth_stays_unknown_below_a_minute_of_history() {
        let mut groups = vec![group("a")];
        let growth = [("a".to_string(), 5)].into_iter().collect();
        set_growth(&mut groups, &growth, 30);
        assert_eq!(groups[0].growth_bytes, None);
    }

    #[test]
    fn growth_is_set_per_group_with_enough_history() {
        let mut groups = vec![group("a"), group("b")];
        let growth = [("a".to_string(), 5)].into_iter().collect();
        set_growth(&mut groups, &growth, 600);
        assert_eq!(groups[0].growth_bytes, Some(5));
        assert_eq!(groups[1].growth_bytes, None);
    }

    #[test]
    fn apply_history_measures_growth_across_calls() {
        let dir = std::env::temp_dir().join(format!("vitals-report-{}", std::process::id()));
        let path = dir.join("history.json");
        let normal = types::PressureLevel::Normal;

        let mut first = vec![Group {
            footprint_bytes: 1_000,
            ..group("a")
        }];
        assert_eq!(apply_history(&path, 1_000, normal, &mut first), 0);
        assert_eq!(first[0].growth_bytes, None);

        let mut second = vec![Group {
            footprint_bytes: 4_000,
            ..group("a")
        }];
        assert_eq!(apply_history(&path, 1_300, normal, &mut second), 300);
        assert_eq!(second[0].growth_bytes, Some(3_000));

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
