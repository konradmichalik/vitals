//! §9 actions — all manual, confirmed, and reversible-or-harmless. No
//! timer-driven cleanup; the CLI is responsible for confirmation before
//! calling `execute`, and for never offering a bulk "kill all" shortcut.

use crate::error::VitalsError;
use crate::probes::shell;

/// Every name `vitals --fix <name>` accepts — the single source of truth
/// shared by the CLI's parser error message and the rules' contract test,
/// so a rule can never again advertise an action that doesn't exist.
pub const ACTION_NAMES: &[&str] = &[
    "poweroff",
    "stop_project",
    "stop_backup",
    "add_exclusions",
    "kill_orphaned_agents",
    "kill_session",
    "quit_app",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Poweroff,
    StopProject(String),
    StopBackup,
    AddExclusions(Vec<String>),
    KillOrphanedAgents(Vec<u32>),
    KillSession(u32),
    /// A normal quit request, the same as Cmd-Q: the app gets to ask
    /// about unsaved work. Never a signal.
    QuitApp(String),
}

impl Action {
    /// Human-readable preview of the command this action will run —
    /// what `--dry-run` prints instead of executing.
    pub fn describe(&self) -> String {
        match self {
            Action::Poweroff => "ddev poweroff".to_string(),
            Action::StopProject(name) => format!("ddev stop {name}"),
            Action::StopBackup => "tmutil stopbackup".to_string(),
            Action::AddExclusions(paths) => format!("tmutil addexclusion {}", paths.join(" ")),
            Action::KillOrphanedAgents(pids) => format!("kill {}", join_pids(pids)),
            Action::KillSession(pid) => format!("kill {pid}"),
            Action::QuitApp(app) => format!("osascript -e '{}'", quit_script(app)),
        }
    }

    pub fn execute(&self) -> Result<(), VitalsError> {
        match self {
            Action::Poweroff => shell::run("ddev", &["poweroff"]).map(drop),
            Action::StopProject(name) => shell::run("ddev", &["stop", name]).map(drop),
            Action::StopBackup => shell::run("tmutil", &["stopbackup"]).map(drop),
            Action::AddExclusions(paths) => {
                let mut args = vec!["addexclusion"];
                args.extend(paths.iter().map(String::as_str));
                shell::run("tmutil", &args).map(drop)
            }
            Action::KillOrphanedAgents(pids) => pids
                .iter()
                .try_for_each(|&pid| terminate_with_escalation(pid)),
            Action::KillSession(pid) => terminate_with_escalation(*pid),
            Action::QuitApp(app) => shell::run("osascript", &["-e", &quit_script(app)]).map(drop),
        }
    }

    /// `quit_app` interpolates the name into AppleScript, so a name that
    /// could close the string literal is refused here rather than trusted.
    pub fn quit_app(app: &str) -> Result<Action, String> {
        if crate::groups::quit_target_is_safe(app) {
            Ok(Action::QuitApp(app.to_string()))
        } else {
            Err(format!("refusing to quit `{app}`"))
        }
    }
}

fn quit_script(app: &str) -> String {
    format!("tell application \"{app}\" to quit")
}

fn join_pids(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_alive(pid: u32) -> bool {
    shell::run("kill", &["-0", &pid.to_string()]).is_ok()
}

/// Sends `SIGTERM`, waits a grace period, then escalates to `SIGKILL` only
/// if the process is still alive (§9: "TERM then KILL after grace").
fn terminate_with_escalation(pid: u32) -> Result<(), VitalsError> {
    shell::run("kill", &["-TERM", &pid.to_string()]).map(drop)?;
    std::thread::sleep(std::time::Duration::from_secs(2));
    if is_alive(pid) {
        shell::run("kill", &["-KILL", &pid.to_string()]).map(drop)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_poweroff() {
        assert_eq!(Action::Poweroff.describe(), "ddev poweroff");
    }

    #[test]
    fn describes_stop_project_with_name() {
        assert_eq!(
            Action::StopProject("witte".to_string()).describe(),
            "ddev stop witte"
        );
    }

    #[test]
    fn describes_stop_backup() {
        assert_eq!(Action::StopBackup.describe(), "tmutil stopbackup");
    }

    #[test]
    fn describes_add_exclusions_with_all_paths() {
        let action = Action::AddExclusions(vec!["~/.orbstack".to_string(), "~/.ddev".to_string()]);
        assert_eq!(action.describe(), "tmutil addexclusion ~/.orbstack ~/.ddev");
    }

    #[test]
    fn describes_kill_orphaned_agents_with_all_pids() {
        let action = Action::KillOrphanedAgents(vec![98823, 98824]);
        assert_eq!(action.describe(), "kill 98823 98824");
    }

    #[test]
    fn describes_kill_session_with_single_pid() {
        assert_eq!(Action::KillSession(90548).describe(), "kill 90548");
    }

    #[test]
    fn describes_quit_app_as_a_normal_quit_request() {
        assert_eq!(
            Action::quit_app("Slack").unwrap().describe(),
            "osascript -e 'tell application \"Slack\" to quit'"
        );
    }

    #[test]
    fn refuses_a_name_that_would_break_out_of_the_applescript_string() {
        assert!(Action::quit_app("Slack\" to do shell script \"rm -rf ~").is_err());
        assert!(Action::quit_app("Finder").is_err());
    }
}
