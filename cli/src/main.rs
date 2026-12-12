use std::io::{IsTerminal, Write};
use std::process::ExitCode;

use clap::Parser;
use vitals_core::actions::Action;
use vitals_core::config::Config;
use vitals_core::report::Mode;
use vitals_core::types::{Finding, Group, PostMortem, PressureLevel, Severity, VitalsReport};

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
/// Changes smaller than this read as "steady" rather than as noise.
const STEADY_BYTES: i64 = 50 * 1024 * 1024;

/// What is eating your Mac's memory right now, and is it growing?
#[derive(Parser)]
#[command(name = "vitals", version, about)]
struct Cli {
    /// Output machine-readable JSON instead of the TTY report
    #[arg(long)]
    json: bool,

    /// Disable colored output
    #[arg(long)]
    no_color: bool,

    /// Show what grew in the 10 minutes before the last unclean shutdown
    /// the menubar app detected
    #[arg(long, conflicts_with = "fix")]
    last: bool,

    /// Apply an action: poweroff, stop_project, stop_backup,
    /// add_exclusions, kill_orphaned_agents, kill_session, quit_app
    #[arg(long, value_name = "ACTION")]
    fix: Option<String>,

    /// Target for actions that need one (a DDEV project, a PID, an app)
    #[arg(long, value_name = "VALUE")]
    target: Option<String>,

    /// Show what an action would do without executing it
    #[arg(long)]
    dry_run: bool,

    /// Skip the confirmation prompt (e.g. when a caller like the menubar
    /// app already confirmed via its own dialog)
    #[arg(short = 'y', long)]
    yes: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let use_color = !cli.no_color && std::io::stdout().is_terminal();

    let config = match vitals_core::config::load() {
        Ok(config) => config,
        Err(err) => {
            report_error(&err, cli.json, use_color);
            return ExitCode::FAILURE;
        }
    };

    if let Some(action_name) = &cli.fix {
        return run_fix(action_name, &cli, &config, use_color);
    }

    let history_path = vitals_core::history::default_path().ok();

    if cli.last {
        let incident = history_path
            .as_deref()
            .and_then(vitals_core::history::last_incident);
        if cli.json {
            println!(
                "{}",
                serde_json::to_string(&incident).expect("PostMortem always serializes")
            );
        } else {
            print!("{}", format_incident(incident.as_ref()));
        }
        return ExitCode::SUCCESS;
    }

    match vitals_core::report::collect(&config, Mode::Detailed, history_path.as_deref()) {
        Ok(report) => {
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string(&report).expect("VitalsReport always serializes")
                );
            } else {
                print!("{}", format_tty(&report, use_color));
            }
            ExitCode::from(exit_code_for(&report.findings))
        }
        Err(err) => {
            report_error(&err, cli.json, use_color);
            ExitCode::FAILURE
        }
    }
}

fn run_fix(action_name: &str, cli: &Cli, config: &Config, use_color: bool) -> ExitCode {
    let action = match build_action(action_name, cli.target.as_deref(), config, || {
        vitals_core::report::orphaned_acp_agent_pids(config).map_err(|err| err.to_string())
    }) {
        Ok(action) => action,
        Err(message) => {
            eprintln!("vitals: {message}");
            return ExitCode::FAILURE;
        }
    };

    if cli.dry_run {
        println!("Would run: {}", action.describe());
        return ExitCode::SUCCESS;
    }

    if needs_confirmation(cli.yes, config.actions.require_confirmation) && !confirm(&action) {
        println!("Aborted.");
        return ExitCode::SUCCESS;
    }

    match action.execute() {
        Ok(()) => {
            println!("Done: {}", action.describe());
            ExitCode::SUCCESS
        }
        Err(err) => {
            report_error(&err, cli.json, use_color);
            ExitCode::FAILURE
        }
    }
}

fn needs_confirmation(yes: bool, require_confirmation: bool) -> bool {
    !yes && require_confirmation
}

fn confirm(action: &Action) -> bool {
    print!("Run `{}`? [y/N] ", action.describe());
    let _ = std::io::stdout().flush();
    let mut input = String::new();
    if std::io::stdin().read_line(&mut input).is_err() {
        return false;
    }
    matches!(input.trim().to_lowercase().as_str(), "y" | "yes")
}

/// `orphaned_pids` is only called for `kill_orphaned_agents`, which must
/// re-find the PIDs at the moment it runs rather than trust a report
/// that may be minutes old.
fn build_action(
    name: &str,
    target: Option<&str>,
    config: &Config,
    orphaned_pids: impl FnOnce() -> Result<Vec<u32>, String>,
) -> Result<Action, String> {
    match name {
        "poweroff" => Ok(Action::Poweroff),
        "stop_backup" => Ok(Action::StopBackup),
        "add_exclusions" => {
            if config.watch.timemachine_exclusions.is_empty() {
                return Err(
                    "no `watch.timemachine_exclusions` configured in ~/.vitals.toml".to_string(),
                );
            }
            Ok(Action::AddExclusions(
                config.watch.timemachine_exclusions.clone(),
            ))
        }
        "kill_orphaned_agents" => {
            let pids = orphaned_pids()?;
            if pids.is_empty() {
                return Err("no orphaned ACP agents found".to_string());
            }
            Ok(Action::KillOrphanedAgents(pids))
        }
        "stop_project" => {
            let name = target.ok_or("`stop_project` requires --target <project-name>")?;
            Ok(Action::StopProject(name.to_string()))
        }
        "kill_session" => {
            let pid = target.ok_or("`kill_session` requires --target <pid>")?;
            let pid: u32 = pid
                .parse()
                .map_err(|_| format!("`{pid}` is not a valid PID"))?;
            Ok(Action::KillSession(pid))
        }
        "quit_app" => {
            let app = target.ok_or("`quit_app` requires --target <app-name>")?;
            Action::quit_app(app)
        }
        other => Err(format!(
            "unknown action `{other}` (expected one of: {})",
            vitals_core::actions::ACTION_NAMES.join(", ")
        )),
    }
}

/// Only alerts count: checks are advisory by design.
fn exit_code_for(findings: &[Finding]) -> u8 {
    match findings.iter().map(|f| f.severity).max() {
        Some(Severity::Critical) => 2,
        Some(Severity::Warn) => 1,
        Some(Severity::Info) | None => 0,
    }
}

fn format_tty(report: &VitalsReport, use_color: bool) -> String {
    let paint = |code: &str, text: &str| {
        if use_color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    };
    let memory = &report.memory;
    let mut out = String::new();

    let color = match memory.pressure_level {
        PressureLevel::Normal => "32",
        PressureLevel::Warn => "33",
        PressureLevel::Critical => "31",
    };
    let pressure = paint(color, pressure_label(memory.pressure_level));
    out.push_str(&format!(
        "Memory pressure {pressure} · {} of {} used · swap {}\n\n",
        gb(memory.used_bytes as i64),
        gb(memory.total_bytes as i64),
        gb(memory.swap_used_bytes as i64),
    ));

    let width = report
        .groups
        .iter()
        .map(|g| g.name.chars().count())
        .max()
        .unwrap_or(0);
    let growth_header =
        if report.history_seconds as i64 >= vitals_core::history::MIN_GROWTH_BASIS_SECONDS {
            format!("last {} min", report.history_seconds.div_ceil(60))
        } else {
            "growth".to_string()
        };
    out.push_str(&format!(
        "  {:width$}  {:>8}  {:>10}\n",
        "", "memory", growth_header,
    ));
    for group in &report.groups {
        let growth = format_growth(group.growth_bytes);
        let growth = if group.growth_bytes.unwrap_or(0) >= STEADY_BYTES {
            paint("33", &format!("{growth:>10}"))
        } else {
            format!("{growth:>10}")
        };
        out.push_str(&format!(
            "  {:width$}  {:>8}  {growth}{}\n",
            group.name,
            gb(group.footprint_bytes as i64),
            action_hint(group),
        ));
    }
    if report.history_seconds < vitals_core::history::MIN_GROWTH_BASIS_SECONDS as u64 {
        out.push_str("\n  Growth appears once a minute of history is recorded.\n");
    }

    if !report.findings.is_empty() {
        out.push_str("\nAlerts\n");
        for finding in &report.findings {
            let mark = match finding.severity {
                Severity::Critical => paint("31", "!!"),
                _ => paint("33", "! "),
            };
            out.push_str(&format!("  {mark} {}\n", finding.message));
        }
    }

    if let Some(checks) = report.checks.as_ref().filter(|c| !c.is_empty()) {
        out.push_str("\nChecks\n");
        for check in checks {
            out.push_str(&format!("  · {}", check.message));
            if let Some(action) = check.actions.first() {
                out.push_str(&format!("  → vitals --fix {action}"));
            }
            out.push('\n');
        }
    }

    out
}

fn action_hint(group: &Group) -> String {
    match &group.action {
        Some(action) => {
            let target = action
                .target
                .as_deref()
                .map(|t| format!(" --target {}", shell_quote(t)))
                .unwrap_or_default();
            format!("  → vitals --fix {}{target}", action.action)
        }
        None => String::new(),
    }
}

fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn format_incident(incident: Option<&PostMortem>) -> String {
    let Some(incident) = incident else {
        return "No unclean shutdown recorded. The menubar app records sessions; \
                the CLI alone can't tell a freeze from a normal quit.\n"
            .to_string();
    };
    let mut out = format!(
        "Last unclean shutdown: {} (memory pressure {})\n",
        incident.ended_at,
        pressure_label(incident.pressure_level)
    );
    if incident.grew.is_empty() {
        out.push_str("Nothing grew in the minutes before.\n");
        return out;
    }
    out.push_str(&format!(
        "Grew in the {} min before:\n",
        incident.window_seconds.div_ceil(60)
    ));
    for growth in &incident.grew {
        out.push_str(&format!(
            "  {:<24} {:>9}  now {}\n",
            growth.name,
            format_growth(Some(growth.growth_bytes)),
            gb(growth.footprint_bytes as i64)
        ));
    }
    out
}

fn pressure_label(level: PressureLevel) -> &'static str {
    match level {
        PressureLevel::Normal => "normal",
        PressureLevel::Warn => "warning",
        PressureLevel::Critical => "critical",
    }
}

fn format_growth(growth: Option<i64>) -> String {
    match growth {
        None => "–".to_string(),
        Some(bytes) if bytes.abs() < STEADY_BYTES => "steady".to_string(),
        Some(bytes) if bytes > 0 => format!("+{}", gb(bytes)),
        Some(bytes) => format!("−{}", gb(-bytes)),
    }
}

fn gb(bytes: i64) -> String {
    format!("{:.1} GB", bytes as f64 / GB)
}

fn report_error(err: &vitals_core::VitalsError, json: bool, use_color: bool) {
    if json {
        let payload = serde_json::json!({ "schemaVersion": vitals_core::types::SCHEMA_VERSION, "error": err.to_string() });
        println!("{payload}");
    } else if use_color {
        eprintln!("\x1b[31mvitals:\x1b[0m {err}");
    } else {
        eprintln!("vitals: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vitals_core::types::{GroupAction, GroupGrowth, GroupKind, MemoryInfo};

    const GIB: u64 = 1024 * 1024 * 1024;

    fn no_pids() -> Result<Vec<u32>, String> {
        panic!("only kill_orphaned_agents may look up PIDs")
    }

    #[test]
    fn needs_confirmation_when_config_requires_it_and_yes_not_passed() {
        assert!(needs_confirmation(false, true));
    }

    #[test]
    fn skips_confirmation_when_yes_flag_passed() {
        assert!(!needs_confirmation(true, true));
    }

    #[test]
    fn skips_confirmation_when_config_disables_it() {
        assert!(!needs_confirmation(false, false));
    }

    fn finding(rule: &str, severity: Severity) -> Finding {
        Finding {
            rule: rule.to_string(),
            severity,
            message: format!("{rule} message"),
            actions: Vec::new(),
            group: None,
        }
    }

    fn sample_report(groups: Vec<Group>, findings: Vec<Finding>) -> VitalsReport {
        VitalsReport {
            schema_version: vitals_core::types::SCHEMA_VERSION,
            timestamp: "2026-12-12T18:00:00Z".to_string(),
            detailed: true,
            memory: MemoryInfo {
                pressure_level: PressureLevel::Warn,
                total_bytes: 24 * GIB,
                used_bytes: 21 * GIB,
                compressor_bytes: 4 * GIB,
                swap_used_bytes: 3 * GIB,
            },
            groups,
            history_seconds: 600,
            findings,
            checks: Some(vec![Finding {
                actions: vec!["add_exclusions".to_string()],
                ..finding("backup_paths_not_excluded", Severity::Info)
            }]),
        }
    }

    fn group(name: &str, bytes: u64, growth: Option<i64>, action: Option<GroupAction>) -> Group {
        Group {
            id: format!("app:{name}"),
            kind: GroupKind::App,
            name: name.to_string(),
            detail: None,
            footprint_bytes: bytes,
            growth_bytes: growth,
            process_count: 1,
            action,
            parts: Vec::new(),
        }
    }

    #[test]
    fn exit_code_is_zero_with_no_alerts() {
        assert_eq!(exit_code_for(&[]), 0);
    }

    #[test]
    fn exit_code_is_one_with_a_warning() {
        assert_eq!(exit_code_for(&[finding("group_growth", Severity::Warn)]), 1);
    }

    #[test]
    fn exit_code_is_two_with_a_critical_finding() {
        let findings = vec![
            finding("group_growth", Severity::Warn),
            finding("memory_pressure", Severity::Critical),
        ];
        assert_eq!(exit_code_for(&findings), 2);
    }

    #[test]
    fn tty_report_lists_groups_with_growth_and_the_fix_command() {
        let quit = GroupAction {
            action: "quit_app".to_string(),
            target: Some("Google Drive".to_string()),
            label: "Quit".to_string(),
        };
        let report = sample_report(
            vec![
                group("PhpStorm", 5 * GIB, Some(5 * GIB as i64 / 2), None),
                group("Google Drive", GIB, Some(0), Some(quit)),
                group("Slack", GIB, None, None),
            ],
            vec![finding("group_growth", Severity::Warn)],
        );
        let out = format_tty(&report, false);

        assert!(out.starts_with("Memory pressure warning · 21.0 GB of 24.0 GB used · swap 3.0 GB"));
        assert!(out.contains("last 10 min"));
        assert!(out.contains("  PhpStorm        5.0 GB     +2.5 GB\n"));
        assert!(out.contains("steady  → vitals --fix quit_app --target 'Google Drive'"));
        assert!(out.contains("  Slack           1.0 GB           –\n"));
        assert!(out.contains("Alerts\n  !  group_growth message"));
        assert!(out.contains("· backup_paths_not_excluded message  → vitals --fix add_exclusions"));
    }

    #[test]
    fn tty_report_explains_missing_growth_without_history() {
        let mut report = sample_report(vec![group("PhpStorm", GIB, None, None)], Vec::new());
        report.history_seconds = 0;
        assert!(format_tty(&report, false).contains("once a minute of history is recorded"));
    }

    #[test]
    fn formats_growth_and_shrinking() {
        assert_eq!(format_growth(Some(3 * GIB as i64)), "+3.0 GB");
        assert_eq!(format_growth(Some(-(GIB as i64))), "−1.0 GB");
        assert_eq!(format_growth(Some(1024)), "steady");
        assert_eq!(format_growth(None), "–");
    }

    #[test]
    fn formats_an_incident() {
        let incident = PostMortem {
            ended_at: "2026-12-07T15:42:00Z".to_string(),
            pressure_level: PressureLevel::Critical,
            window_seconds: 600,
            grew: vec![GroupGrowth {
                name: "DDEV & containers".to_string(),
                footprint_bytes: 6 * GIB,
                growth_bytes: 3 * GIB as i64,
            }],
        };
        let out = format_incident(Some(&incident));
        assert!(out
            .starts_with("Last unclean shutdown: 2026-12-07T15:42:00Z (memory pressure critical)"));
        assert!(out.contains("Grew in the 10 min before:"));
        assert!(out.contains("DDEV & containers          +3.0 GB  now 6.0 GB"));
    }

    #[test]
    fn says_so_when_no_incident_was_recorded() {
        assert!(format_incident(None).starts_with("No unclean shutdown recorded."));
    }

    #[test]
    fn build_action_poweroff_needs_no_target() {
        assert_eq!(
            build_action("poweroff", None, &Config::default(), no_pids),
            Ok(Action::Poweroff)
        );
    }

    #[test]
    fn build_action_add_exclusions_uses_config_paths() {
        let mut config = Config::default();
        config.watch.timemachine_exclusions = vec!["~/.orbstack".to_string()];
        assert_eq!(
            build_action("add_exclusions", None, &config, no_pids),
            Ok(Action::AddExclusions(vec!["~/.orbstack".to_string()]))
        );
    }

    #[test]
    fn build_action_add_exclusions_errors_when_none_configured() {
        assert!(build_action("add_exclusions", None, &Config::default(), no_pids).is_err());
    }

    #[test]
    fn build_action_kill_orphaned_agents_uses_fresh_pids() {
        assert_eq!(
            build_action("kill_orphaned_agents", None, &Config::default(), || Ok(
                vec![98823, 98824]
            )),
            Ok(Action::KillOrphanedAgents(vec![98823, 98824]))
        );
    }

    #[test]
    fn build_action_kill_orphaned_agents_errors_when_none_found() {
        let err = build_action("kill_orphaned_agents", None, &Config::default(), || {
            Ok(Vec::new())
        })
        .unwrap_err();
        assert_eq!(err, "no orphaned ACP agents found");
    }

    #[test]
    fn build_action_stop_project_requires_target() {
        assert!(build_action("stop_project", None, &Config::default(), no_pids).is_err());
        assert_eq!(
            build_action("stop_project", Some("witte"), &Config::default(), no_pids),
            Ok(Action::StopProject("witte".to_string()))
        );
    }

    #[test]
    fn build_action_kill_session_parses_pid() {
        assert_eq!(
            build_action("kill_session", Some("90548"), &Config::default(), no_pids),
            Ok(Action::KillSession(90548))
        );
        assert!(build_action("kill_session", Some("abc"), &Config::default(), no_pids).is_err());
    }

    #[test]
    fn build_action_quit_app_requires_a_safe_target() {
        assert_eq!(
            build_action("quit_app", Some("Slack"), &Config::default(), no_pids),
            Ok(Action::QuitApp("Slack".to_string()))
        );
        assert!(build_action("quit_app", None, &Config::default(), no_pids).is_err());
        assert!(build_action("quit_app", Some("Finder"), &Config::default(), no_pids).is_err());
    }

    #[test]
    fn build_action_rejects_removed_and_unknown_actions() {
        for name in ["prune_docker_images", "kill_runaway_processes", "nope"] {
            let err = build_action(name, None, &Config::default(), no_pids).unwrap_err();
            assert!(err.starts_with("unknown action"), "{name}: {err}");
        }
    }
}
