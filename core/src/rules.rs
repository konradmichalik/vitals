//! Two kinds of finding.
//!
//! **Alerts** may interrupt with a notification, so there are only two:
//! macOS reports memory pressure, or one group grows faster than the
//! configured threshold. Each names the group behind it.
//!
//! **Checks** are silent: rare, concrete problems with a known fix
//! (Time Machine backing up container data, PhpStorm agents left behind
//! by a closed IDE, a DDEV project stuck in a broken state). They show as
//! one line in the dropdown and never notify.

use crate::config::Config;
use crate::types::{
    AcpAgent, DdevInfo, Finding, Group, GroupKind, PressureLevel, Severity, TimeMachineInfo,
    VitalsReport,
};

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
/// Growth below this isn't worth naming as the cause of pressure.
const NOTABLE_GROWTH_BYTES: i64 = 512 * 1024 * 1024;
/// Changed items above which a running backup is scanning container data
/// rather than ordinary files.
const BACKUP_CHANGED_ITEMS: u64 = 20_000;

pub fn alerts(report: &VitalsReport, config: &Config) -> Vec<Finding> {
    let mut findings: Vec<Finding> = memory_pressure(report).into_iter().collect();
    findings.extend(group_growth(&report.groups, config));
    without_ignored(findings, config)
}

pub fn checks(
    time_machine: &TimeMachineInfo,
    ddev: &DdevInfo,
    acp_agents: &[AcpAgent],
    config: &Config,
) -> Vec<Finding> {
    let findings = [
        backup_scanning_container_data(time_machine),
        backup_paths_not_excluded(time_machine),
        orphaned_acp_agents(acp_agents),
        ddev_project_problems(ddev),
    ]
    .into_iter()
    .flatten()
    .collect();
    without_ignored(findings, config)
}

fn without_ignored(findings: Vec<Finding>, config: &Config) -> Vec<Finding> {
    findings
        .into_iter()
        .filter(|finding| !config.rules.ignore.contains(&finding.rule))
        .collect()
}

/// macOS computes its own pressure level; this echoes it and adds what
/// the level alone can't say — which group is behind it.
fn memory_pressure(report: &VitalsReport) -> Option<Finding> {
    let memory = &report.memory;
    let (severity, label) = match memory.pressure_level {
        PressureLevel::Normal => return None,
        PressureLevel::Warn => (Severity::Warn, "elevated"),
        PressureLevel::Critical => (Severity::Critical, "critical"),
    };

    let culprit = top_grower(&report.groups);
    let cause = match culprit {
        Some(group) => format!(
            " {} grew by {} in 10 min.",
            group.name,
            gb(group.growth_bytes.unwrap_or(0))
        ),
        None => String::new(),
    };
    // Without a grower, point at the largest group something can be done
    // about, so the finding still leads somewhere.
    let target = culprit.or_else(|| report.groups.iter().find(|g| g.action.is_some()));

    Some(Finding {
        rule: "memory_pressure".to_string(),
        severity,
        message: format!(
            "Memory pressure is {label} ({} of {} used, {} swap).{cause}",
            gb(memory.used_bytes as i64),
            gb(memory.total_bytes as i64),
            gb(memory.swap_used_bytes as i64),
        ),
        actions: target
            .and_then(|g| g.action.as_ref())
            .map(|a| vec![a.action.clone()])
            .unwrap_or_default(),
        group: target.map(|g| g.id.clone()),
    })
}

fn top_grower(groups: &[Group]) -> Option<&Group> {
    groups
        .iter()
        .filter(|g| g.growth_bytes.unwrap_or(0) >= NOTABLE_GROWTH_BYTES)
        .max_by_key(|g| g.growth_bytes.unwrap_or(0))
}

/// One finding per group, so each can be notified (and silenced) on its
/// own. "System" and the folded rest are left out: there is nothing to do
/// about either, and an alert must always lead to an action or a cause.
fn group_growth<'a>(groups: &'a [Group], config: &'a Config) -> impl Iterator<Item = Finding> + 'a {
    let threshold = (config.thresholds.growth_warn_gb * GB) as i64;
    groups
        .iter()
        .filter(|g| g.kind != GroupKind::System && g.id != "other")
        .filter(move |g| g.growth_bytes.unwrap_or(0) >= threshold)
        .map(|g| Finding {
            rule: "group_growth".to_string(),
            severity: Severity::Warn,
            message: format!(
                "{} grew by {} in 10 min (now {}).",
                g.name,
                gb(g.growth_bytes.unwrap_or(0)),
                gb(g.footprint_bytes as i64),
            ),
            actions: g.action.iter().map(|a| a.action.clone()).collect(),
            group: Some(g.id.clone()),
        })
}

fn backup_scanning_container_data(time_machine: &TimeMachineInfo) -> Option<Finding> {
    let changed_items = time_machine.changed_item_count.unwrap_or(0);
    (time_machine.running && changed_items > BACKUP_CHANGED_ITEMS).then(|| Finding {
        rule: "backup_scanning_container_data".to_string(),
        severity: Severity::Info,
        message: format!("Time Machine is scanning {changed_items} changed items"),
        actions: vec!["stop_backup".to_string(), "add_exclusions".to_string()],
        group: None,
    })
}

fn backup_paths_not_excluded(time_machine: &TimeMachineInfo) -> Option<Finding> {
    let included: Vec<&str> = time_machine
        .exclusions
        .iter()
        .filter(|exclusion| !exclusion.excluded)
        .map(|exclusion| exclusion.path.as_str())
        .collect();

    (!included.is_empty()).then(|| Finding {
        rule: "backup_paths_not_excluded".to_string(),
        severity: Severity::Info,
        message: format!("Time Machine backs up {}", included.join(", ")),
        actions: vec!["add_exclusions".to_string()],
        group: None,
    })
}

fn orphaned_acp_agents(acp_agents: &[AcpAgent]) -> Option<Finding> {
    let orphaned: Vec<&str> = acp_agents
        .iter()
        .filter(|agent| agent.orphaned)
        .map(|agent| agent.ide_version.as_str())
        .collect();

    (!orphaned.is_empty()).then(|| Finding {
        rule: "orphaned_acp_agents".to_string(),
        severity: Severity::Info,
        message: format!(
            "{} PhpStorm agent(s) left behind by {}",
            orphaned.len(),
            orphaned.join(", ")
        ),
        actions: vec!["kill_orphaned_agents".to_string()],
        group: Some("app:PhpStorm".to_string()),
    })
}

fn ddev_project_problems(ddev: &DdevInfo) -> Option<Finding> {
    (!ddev.problems.is_empty()).then(|| Finding {
        rule: "ddev_project_problems".to_string(),
        severity: Severity::Info,
        message: format!(
            "DDEV project(s) in a problem state: {}",
            ddev.problems.join(", ")
        ),
        actions: vec!["stop_project".to_string()],
        group: Some("containers".to_string()),
    })
}

fn gb(bytes: i64) -> String {
    format!("{:.1} GB", bytes as f64 / GB)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{GroupAction, MemoryInfo, TmExclusion};

    const GIB: u64 = 1024 * 1024 * 1024;

    fn group(id: &str, kind: GroupKind, bytes: u64, growth: Option<i64>) -> Group {
        Group {
            id: id.to_string(),
            kind,
            name: id.trim_start_matches("app:").to_string(),
            detail: None,
            footprint_bytes: bytes,
            growth_bytes: growth,
            process_count: 1,
            action: None,
            parts: Vec::new(),
        }
    }

    fn report(pressure: PressureLevel, groups: Vec<Group>) -> VitalsReport {
        VitalsReport {
            schema_version: crate::types::SCHEMA_VERSION,
            timestamp: "2026-12-12T18:00:00Z".to_string(),
            detailed: true,
            memory: MemoryInfo {
                pressure_level: pressure,
                total_bytes: 24 * GIB,
                used_bytes: 21 * GIB,
                compressor_bytes: 4 * GIB,
                swap_used_bytes: 3 * GIB,
            },
            groups,
            history_seconds: 600,
            findings: Vec::new(),
            checks: None,
        }
    }

    fn idle_tm() -> TimeMachineInfo {
        TimeMachineInfo {
            running: false,
            phase: None,
            changed_item_count: None,
            exclusions: Vec::new(),
        }
    }

    #[test]
    fn nothing_fires_on_a_calm_machine() {
        let r = report(
            PressureLevel::Normal,
            vec![group("app:PhpStorm", GroupKind::Ide, 3 * GIB, Some(0))],
        );
        assert!(alerts(&r, &Config::default()).is_empty());
        assert!(checks(&idle_tm(), &DdevInfo::default(), &[], &Config::default()).is_empty());
    }

    #[test]
    fn memory_pressure_names_the_group_that_grew_most() {
        let r = report(
            PressureLevel::Warn,
            vec![
                group(
                    "containers",
                    GroupKind::Containers,
                    6 * GIB,
                    Some(3 * GIB as i64),
                ),
                group("app:PhpStorm", GroupKind::Ide, 4 * GIB, Some(GIB as i64)),
            ],
        );
        let finding = &alerts(&r, &Config::default())[0];
        assert_eq!(finding.rule, "memory_pressure");
        assert_eq!(finding.severity, Severity::Warn);
        assert_eq!(finding.group.as_deref(), Some("containers"));
        assert_eq!(
            finding.message,
            "Memory pressure is elevated (21.0 GB of 24.0 GB used, 3.0 GB swap). \
             containers grew by 3.0 GB in 10 min."
        );
    }

    #[test]
    fn memory_pressure_is_critical_when_macos_says_so() {
        let r = report(PressureLevel::Critical, Vec::new());
        assert_eq!(
            alerts(&r, &Config::default())[0].severity,
            Severity::Critical
        );
    }

    #[test]
    fn memory_pressure_without_a_grower_points_at_a_group_with_an_action() {
        let mut slack = group("app:Slack", GroupKind::App, GIB, Some(0));
        slack.action = Some(GroupAction {
            action: "quit_app".to_string(),
            target: Some("Slack".to_string()),
            label: "Quit".to_string(),
        });
        let r = report(
            PressureLevel::Warn,
            vec![group("system", GroupKind::System, 3 * GIB, Some(0)), slack],
        );
        let finding = &alerts(&r, &Config::default())[0];
        assert_eq!(finding.group.as_deref(), Some("app:Slack"));
        assert_eq!(finding.actions, vec!["quit_app".to_string()]);
        assert!(finding.message.ends_with("swap)."));
    }

    #[test]
    fn group_growth_fires_per_group_above_the_threshold() {
        let r = report(
            PressureLevel::Normal,
            vec![
                group(
                    "app:PhpStorm",
                    GroupKind::Ide,
                    5 * GIB,
                    Some(5 * GIB as i64 / 2),
                ),
                group("app:Slack", GroupKind::App, GIB, Some(GIB as i64)),
            ],
        );
        let findings = alerts(&r, &Config::default());
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule, "group_growth");
        assert_eq!(findings[0].group.as_deref(), Some("app:PhpStorm"));
        assert_eq!(
            findings[0].message,
            "PhpStorm grew by 2.5 GB in 10 min (now 5.0 GB)."
        );
    }

    #[test]
    fn group_growth_threshold_is_configurable() {
        let mut config = Config::default();
        config.thresholds.growth_warn_gb = 0.5;
        let r = report(
            PressureLevel::Normal,
            vec![group("app:Slack", GroupKind::App, GIB, Some(GIB as i64))],
        );
        assert_eq!(alerts(&r, &config).len(), 1);
    }

    #[test]
    fn group_growth_ignores_system_and_unknown_growth() {
        let r = report(
            PressureLevel::Normal,
            vec![
                group("system", GroupKind::System, 9 * GIB, Some(4 * GIB as i64)),
                group("app:PhpStorm", GroupKind::Ide, 9 * GIB, None),
            ],
        );
        assert!(alerts(&r, &Config::default()).is_empty());
    }

    #[test]
    fn ignored_rules_are_filtered_out() {
        let mut config = Config::default();
        config.rules.ignore = vec!["memory_pressure".to_string()];
        let r = report(PressureLevel::Critical, Vec::new());
        assert!(alerts(&r, &config).is_empty());
    }

    #[test]
    fn backup_scan_check_fires_on_a_large_running_backup() {
        let tm = TimeMachineInfo {
            running: true,
            changed_item_count: Some(48_000),
            ..idle_tm()
        };
        let findings = checks(&tm, &DdevInfo::default(), &[], &Config::default());
        assert_eq!(findings[0].rule, "backup_scanning_container_data");
        assert_eq!(findings[0].severity, Severity::Info);
    }

    #[test]
    fn backup_paths_check_names_included_paths() {
        let tm = TimeMachineInfo {
            exclusions: vec![
                TmExclusion {
                    path: "~/.orbstack".to_string(),
                    excluded: false,
                },
                TmExclusion {
                    path: "~/.ddev".to_string(),
                    excluded: true,
                },
            ],
            ..idle_tm()
        };
        let findings = checks(&tm, &DdevInfo::default(), &[], &Config::default());
        assert_eq!(findings[0].message, "Time Machine backs up ~/.orbstack");
    }

    #[test]
    fn orphaned_agents_check_points_at_phpstorm() {
        let agents = vec![AcpAgent {
            pid: 1,
            etime_seconds: 60,
            ide_version: "PhpStorm2026.1".to_string(),
            orphaned: true,
        }];
        let findings = checks(
            &idle_tm(),
            &DdevInfo::default(),
            &agents,
            &Config::default(),
        );
        assert_eq!(findings[0].rule, "orphaned_acp_agents");
        assert_eq!(findings[0].group.as_deref(), Some("app:PhpStorm"));
    }

    #[test]
    fn ddev_problem_check_names_the_project() {
        let ddev = DdevInfo {
            problems: vec!["old-shop".to_string()],
            ..Default::default()
        };
        let findings = checks(&idle_tm(), &ddev, &[], &Config::default());
        assert!(findings[0].message.ends_with("old-shop"));
    }

    #[test]
    fn every_action_a_finding_suggests_is_a_known_cli_action() {
        let tm = TimeMachineInfo {
            running: true,
            changed_item_count: Some(48_000),
            exclusions: vec![TmExclusion {
                path: "~/.orbstack".to_string(),
                excluded: false,
            }],
            ..idle_tm()
        };
        let ddev = DdevInfo {
            problems: vec!["x".to_string()],
            ..Default::default()
        };
        let agents = vec![AcpAgent {
            pid: 1,
            etime_seconds: 60,
            ide_version: "PhpStorm2026.1".to_string(),
            orphaned: true,
        }];
        let actions: Vec<String> = checks(&tm, &ddev, &agents, &Config::default())
            .into_iter()
            .flat_map(|f| f.actions)
            .collect();
        assert!(!actions.is_empty());
        for action in actions {
            assert!(
                crate::actions::ACTION_NAMES.contains(&action.as_str()),
                "unknown action {action}"
            );
        }
    }
}
