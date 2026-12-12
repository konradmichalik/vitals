//! Folds the raw process table into the units a person thinks in: an app
//! with all its helpers, one agent session with everything it spawned,
//! the container VM. Pure — every input is passed in, so each rule here
//! is testable without a Mac.
//!
//! Ownership is decided by walking each process's parent chain until
//! something claims it, nearest first:
//!
//! 1. a confirmed Claude Code session (so a session's MCP servers and
//!    test runners count toward that session, not toward the terminal
//!    that hosts it),
//! 2. a PhpStorm ACP agent path (an orphaned agent's parent is `launchd`,
//!    so without this it would fall through to "system"),
//! 3. the outermost `.app` bundle in the executable path (Chrome's
//!    renderer helpers live in nested bundles inside Chrome's own).
//!
//! What nothing claims is "system". That includes XPC services launched
//! by `launchd` on an app's behalf, such as Safari's web content
//! processes: `ps` doesn't expose the "responsible process" macOS tracks
//! for those, so they can't be attributed here.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use crate::probes::processes::ProcessEntry;
use crate::types::{
    AcpAgent, ClaudeSession, DdevInfo, DockerContainer, Group, GroupAction, GroupKind, GroupPart,
};

/// Groups smaller than this are folded into one `other` group, so the
/// list stays about the things big enough to matter.
pub const FOLD_BELOW_BYTES: u64 = 100 * 1024 * 1024;
const MAX_PARTS: usize = 5;
const MAX_DEPTH: usize = 64;

const CONTAINER_RUNTIMES: &[&str] = &["OrbStack", "Docker"];
const BROWSERS: &[&str] = &[
    "Arc",
    "Brave Browser",
    "Chromium",
    "Dia",
    "Firefox",
    "Google Chrome",
    "Google Chrome Canary",
    "Microsoft Edge",
    "Opera",
    "Orion",
    "Safari",
    "Vivaldi",
    "Zen",
];
const IDES: &[&str] = &[
    "CLion",
    "Cursor",
    "DataGrip",
    "GoLand",
    "IntelliJ IDEA",
    "PhpStorm",
    "PyCharm",
    "Rider",
    "RustRover",
    "Visual Studio Code",
    "WebStorm",
    "Xcode",
    "Zed",
];

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Owner {
    Agent(u32),
    App(String),
    System,
}

/// Everything grouping needs besides the process table. `ddev` and
/// `containers` are only present in a detailed report.
#[derive(Debug)]
pub struct Context<'a> {
    pub footprints: &'a HashMap<u32, u64>,
    pub sessions: &'a [ClaudeSession],
    pub acp_agents: &'a [AcpAgent],
    pub ddev: Option<&'a DdevInfo>,
    pub containers: Option<&'a [DockerContainer]>,
}

impl Default for Context<'_> {
    fn default() -> Self {
        static NO_FOOTPRINTS: LazyLock<HashMap<u32, u64>> = LazyLock::new(HashMap::new);
        Context {
            footprints: &NO_FOOTPRINTS,
            sessions: &[],
            acp_agents: &[],
            ddev: None,
            containers: None,
        }
    }
}

pub fn build(processes: &[ProcessEntry], context: &Context) -> Vec<Group> {
    let by_pid: HashMap<u32, &ProcessEntry> = processes.iter().map(|p| (p.pid, p)).collect();
    let session_pids: HashMap<u32, &ClaudeSession> =
        context.sessions.iter().map(|s| (s.pid, s)).collect();

    let mut owned: BTreeMap<Owner, Vec<(&ProcessEntry, u64)>> = BTreeMap::new();
    for process in processes {
        let owner = owner_of(process, &by_pid, &session_pids);
        let bytes = context
            .footprints
            .get(&process.pid)
            .copied()
            // `top` failing must not blank the list: RSS undercounts
            // compressed memory but still ranks groups sensibly.
            .unwrap_or(process.rss_bytes);
        owned.entry(owner).or_default().push((process, bytes));
    }

    let mut groups: Vec<Group> = owned
        .into_iter()
        .map(|(owner, members)| group_for(owner, &members, &session_pids, context))
        .collect();

    groups.sort_by_key(|item| std::cmp::Reverse(item.footprint_bytes));
    fold_small(groups)
}

fn owner_of(
    process: &ProcessEntry,
    by_pid: &HashMap<u32, &ProcessEntry>,
    sessions: &HashMap<u32, &ClaudeSession>,
) -> Owner {
    let mut current = process;
    for _ in 0..MAX_DEPTH {
        if sessions.contains_key(&current.pid) {
            return Owner::Agent(current.pid);
        }
        if is_acp_agent_path(&current.command) {
            return Owner::App("PhpStorm".to_string());
        }
        if let Some(app) = outermost_bundle(&current.comm) {
            return Owner::App(app);
        }
        if current.ppid == current.pid || current.ppid <= 1 {
            break;
        }
        match by_pid.get(&current.ppid) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    Owner::System
}

fn is_acp_agent_path(command: &str) -> bool {
    command.contains("/acp-agents/") && command.contains("PhpStorm")
}

/// `/Applications/Google Chrome.app/.../Google Chrome Helper.app/...` →
/// `Google Chrome`: the first `.app` segment is the app the user knows.
pub(crate) fn outermost_bundle(path: &str) -> Option<String> {
    path.split('/')
        .find_map(|segment| segment.strip_suffix(".app"))
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn kind_of(owner: &Owner) -> GroupKind {
    match owner {
        Owner::Agent(_) => GroupKind::Agent,
        Owner::System => GroupKind::System,
        Owner::App(name) if CONTAINER_RUNTIMES.contains(&name.as_str()) => GroupKind::Containers,
        Owner::App(name) if BROWSERS.contains(&name.as_str()) => GroupKind::Browser,
        Owner::App(name) if IDES.contains(&name.as_str()) => GroupKind::Ide,
        Owner::App(_) => GroupKind::App,
    }
}

fn group_for(
    owner: Owner,
    members: &[(&ProcessEntry, u64)],
    sessions: &HashMap<u32, &ClaudeSession>,
    context: &Context,
) -> Group {
    let kind = kind_of(&owner);
    let footprint_bytes = members.iter().map(|(_, bytes)| bytes).sum();
    let process_count = members.len() as u32;
    let process_parts = largest_processes(members);

    let (id, name, detail, action, parts) = match (&owner, kind) {
        (Owner::Agent(pid), _) => {
            let session = sessions.get(pid);
            let project = session
                .and_then(|s| s.working_directory.as_deref())
                .and_then(|dir| dir.rsplit('/').next())
                .filter(|name| !name.is_empty());
            let name = match project {
                Some(project) => format!("Claude Code · {project}"),
                None => format!("Claude Code · pid {pid}"),
            };
            let detail = session.map(|s| format!("running {}", format_age(s.etime_seconds)));
            let action = Some(GroupAction {
                action: "kill_session".to_string(),
                target: Some(pid.to_string()),
                label: "End".to_string(),
            });
            (format!("agent:{pid}"), name, detail, action, process_parts)
        }
        (Owner::App(app), GroupKind::Containers) => {
            let running = context.ddev.map(|ddev| ddev.running.len()).unwrap_or(0);
            let detail = context.ddev.map(|_| match running {
                0 => format!("{app} VM · no DDEV project running"),
                1 => format!("{app} VM · 1 DDEV project running"),
                n => format!("{app} VM · {n} DDEV projects running"),
            });
            let action = (running > 0).then(|| GroupAction {
                action: "poweroff".to_string(),
                target: None,
                label: "Power off".to_string(),
            });
            let parts = match context.containers {
                Some(containers) => container_parts(containers),
                None => process_parts,
            };
            (
                "containers".to_string(),
                "DDEV & containers".to_string(),
                detail,
                action,
                parts,
            )
        }
        (Owner::App(app), GroupKind::Ide) => {
            let orphaned = context.acp_agents.iter().filter(|a| a.orphaned).count();
            let detail = (orphaned > 0).then(|| match orphaned {
                1 => "1 orphaned agent".to_string(),
                n => format!("{n} orphaned agents"),
            });
            let action = (orphaned > 0).then(|| GroupAction {
                action: "kill_orphaned_agents".to_string(),
                target: None,
                label: "Quit orphans".to_string(),
            });
            (
                format!("app:{app}"),
                app.clone(),
                detail,
                action,
                process_parts,
            )
        }
        (Owner::App(app), GroupKind::Browser) => {
            // Shown, never offered: quitting a browser loses tabs and
            // form input, and the freed memory comes back with the tabs.
            (format!("app:{app}"), app.clone(), None, None, process_parts)
        }
        (Owner::App(app), _) => {
            let action = quit_target_is_safe(app).then(|| GroupAction {
                action: "quit_app".to_string(),
                target: Some(app.clone()),
                label: "Quit".to_string(),
            });
            (
                format!("app:{app}"),
                app.clone(),
                None,
                action,
                process_parts,
            )
        }
        (Owner::System, _) => (
            "system".to_string(),
            "macOS & services".to_string(),
            Some("Not reclaimable while the Mac runs".to_string()),
            None,
            process_parts,
        ),
    };

    Group {
        id,
        kind,
        name,
        detail,
        footprint_bytes,
        growth_bytes: None,
        process_count,
        action,
        parts,
    }
}

/// The names `actions::Action::QuitApp` accepts — kept identical so the
/// dropdown never offers a quit that the CLI would then refuse.
pub(crate) fn quit_target_is_safe(app: &str) -> bool {
    !app.is_empty() && !app.contains(['"', '\\']) && app != "Finder" && app != "Vitals"
}

fn largest_processes(members: &[(&ProcessEntry, u64)]) -> Vec<GroupPart> {
    let mut by_name: BTreeMap<String, u64> = BTreeMap::new();
    for (process, bytes) in members {
        let name = process.comm.rsplit('/').next().unwrap_or(&process.comm);
        *by_name.entry(name.to_string()).or_default() += bytes;
    }
    if by_name.len() < 2 {
        return Vec::new();
    }
    let mut parts: Vec<GroupPart> = by_name
        .into_iter()
        .map(|(name, footprint_bytes)| GroupPart {
            name,
            footprint_bytes,
            action: None,
        })
        .collect();
    parts.sort_by_key(|item| std::cmp::Reverse(item.footprint_bytes));
    parts.truncate(MAX_PARTS);
    parts
}

/// Memory per DDEV project (or compose project) inside the VM, from
/// `docker stats`. These are figures from inside the VM: they explain how
/// the VM's footprint is split, they don't add up to it.
fn container_parts(containers: &[DockerContainer]) -> Vec<GroupPart> {
    let mut by_project: BTreeMap<String, (u64, bool)> = BTreeMap::new();
    for container in containers {
        let (name, is_ddev) = match (&container.ddev_project, &container.compose_project) {
            (Some(project), _) => (project.clone(), true),
            (None, _) if container.ddev_managed => ("DDEV router & services".to_string(), false),
            (None, Some(compose)) => (compose.clone(), false),
            (None, None) => (container.name.clone(), false),
        };
        let entry = by_project.entry(name).or_default();
        entry.0 += container.mem_bytes;
        entry.1 |= is_ddev;
    }
    let mut parts: Vec<GroupPart> = by_project
        .into_iter()
        .map(|(name, (footprint_bytes, is_ddev))| GroupPart {
            action: is_ddev.then(|| GroupAction {
                action: "stop_project".to_string(),
                target: Some(name.clone()),
                label: "Stop".to_string(),
            }),
            name,
            footprint_bytes,
        })
        .collect();
    parts.sort_by_key(|item| std::cmp::Reverse(item.footprint_bytes));
    parts
}

fn fold_small(groups: Vec<Group>) -> Vec<Group> {
    let (mut kept, small): (Vec<Group>, Vec<Group>) = groups
        .into_iter()
        .partition(|g| g.footprint_bytes >= FOLD_BELOW_BYTES || g.kind == GroupKind::Containers);
    if small.is_empty() {
        return kept;
    }
    kept.push(Group {
        id: "other".to_string(),
        kind: GroupKind::App,
        name: "Everything else".to_string(),
        detail: Some(match small.len() {
            1 => "1 small group".to_string(),
            n => format!("{n} small groups"),
        }),
        footprint_bytes: small.iter().map(|g| g.footprint_bytes).sum(),
        growth_bytes: None,
        process_count: small.iter().map(|g| g.process_count).sum(),
        action: None,
        parts: Vec::new(),
    });
    kept
}

fn format_age(seconds: u64) -> String {
    match seconds {
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86_400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn process(pid: u32, ppid: u32, comm: &str) -> ProcessEntry {
        ProcessEntry {
            pid,
            ppid,
            etime_seconds: 60,
            cpu_percent: 0.0,
            rss_bytes: 0,
            comm: comm.to_string(),
            command: comm.to_string(),
        }
    }

    fn session(pid: u32, dir: &str) -> ClaudeSession {
        ClaudeSession {
            pid,
            etime_seconds: 7200,
            cpu_percent: 0.0,
            rss_bytes: 0,
            kind: "cli".to_string(),
            version: "2.1.228".to_string(),
            working_directory: Some(dir.to_string()),
        }
    }

    fn footprints(pairs: &[(u32, u64)]) -> HashMap<u32, u64> {
        pairs.iter().copied().collect()
    }

    fn find<'a>(groups: &'a [Group], id: &str) -> &'a Group {
        groups
            .iter()
            .find(|g| g.id == id)
            .unwrap_or_else(|| panic!("no group {id} in {groups:?}"))
    }

    const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
    const CHROME_RENDERER: &str = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/131.0/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer)";
    const WARP: &str = "/Applications/Warp.app/Contents/MacOS/stable";
    const PHPSTORM: &str = "/Users/km/Applications/PhpStorm.app/Contents/MacOS/phpstorm";
    const ORBSTACK_VM: &str = "/Applications/OrbStack.app/Contents/Frameworks/OrbStack Helper.app/Contents/MacOS/OrbStack Helper";

    #[test]
    fn outermost_bundle_names_the_app_not_its_nested_helper() {
        assert_eq!(
            outermost_bundle(CHROME_RENDERER).as_deref(),
            Some("Google Chrome")
        );
        assert_eq!(outermost_bundle("/usr/sbin/cfprefsd"), None);
    }

    #[test]
    fn sums_an_apps_helpers_into_one_group() {
        let processes = vec![process(10, 1, CHROME), process(11, 10, CHROME_RENDERER)];
        let fp = footprints(&[(10, 400 * MB), (11, 900 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        let chrome = find(&groups, "app:Google Chrome");
        assert_eq!(chrome.footprint_bytes, 1300 * MB);
        assert_eq!(chrome.kind, GroupKind::Browser);
        assert_eq!(chrome.process_count, 2);
        assert!(chrome.action.is_none(), "browsers are shown, never offered");
    }

    /// Claude Code runs inside Warp: the session and its MCP server must
    /// count toward the session, not toward the terminal hosting it.
    #[test]
    fn attributes_an_agents_children_to_the_session_not_the_terminal() {
        let processes = vec![
            process(100, 1, WARP),
            process(101, 100, "/bin/zsh"),
            process(102, 101, "claude"),
            process(103, 102, "node"),
        ];
        let fp = footprints(&[
            (100, 300 * MB),
            (101, 5 * MB),
            (102, 700 * MB),
            (103, 400 * MB),
        ]);
        let sessions = vec![session(102, "/Users/km/Sites/verdi")];
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                sessions: &sessions,
                ..Default::default()
            },
        );
        let agent = find(&groups, "agent:102");
        assert_eq!(agent.footprint_bytes, 1100 * MB);
        assert_eq!(agent.name, "Claude Code · verdi");
        assert_eq!(agent.detail.as_deref(), Some("running 2 h"));
        assert_eq!(
            agent.action,
            Some(GroupAction {
                action: "kill_session".to_string(),
                target: Some("102".to_string()),
                label: "End".to_string(),
            })
        );
        assert_eq!(find(&groups, "app:Warp").footprint_bytes, 305 * MB);
    }

    /// An orphaned agent's parent is `launchd`, so walking up never
    /// reaches PhpStorm — the agent path has to claim it directly.
    #[test]
    fn attributes_an_orphaned_acp_agent_to_phpstorm() {
        let mut agent = process(200, 1, "node");
        agent.command = "node /Users/km/Library/Caches/JetBrains/PhpStorm2026.1/acp-agents/claude-acp/0.24.2/node_modules/.bin/claude-agent-acp".to_string();
        let processes = vec![process(199, 1, PHPSTORM), agent];
        let fp = footprints(&[(199, 3000 * MB), (200, 300 * MB)]);
        let acp = vec![AcpAgent {
            pid: 200,
            etime_seconds: 60,
            ide_version: "PhpStorm2026.1".to_string(),
            orphaned: true,
        }];
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                acp_agents: &acp,
                ..Default::default()
            },
        );
        let ide = find(&groups, "app:PhpStorm");
        assert_eq!(ide.footprint_bytes, 3300 * MB);
        assert_eq!(ide.kind, GroupKind::Ide);
        assert_eq!(ide.detail.as_deref(), Some("1 orphaned agent"));
        assert_eq!(
            ide.action.as_ref().map(|a| a.action.as_str()),
            Some("kill_orphaned_agents")
        );
    }

    #[test]
    fn container_vm_gets_per_project_parts_in_a_detailed_report() {
        let processes = vec![process(300, 1, ORBSTACK_VM)];
        let fp = footprints(&[(300, 6000 * MB)]);
        let ddev = DdevInfo {
            running: vec!["witte".to_string()],
            ..Default::default()
        };
        let containers = vec![
            container("ddev-witte-web", Some("witte"), true, 900 * MB),
            container("ddev-witte-db", Some("witte"), true, 1200 * MB),
            container("ddev-router", None, true, 50 * MB),
        ];
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ddev: Some(&ddev),
                containers: Some(&containers),
                ..Default::default()
            },
        );
        let vm = find(&groups, "containers");
        assert_eq!(vm.kind, GroupKind::Containers);
        assert_eq!(
            vm.detail.as_deref(),
            Some("OrbStack VM · 1 DDEV project running")
        );
        assert_eq!(
            vm.action.as_ref().map(|a| a.action.as_str()),
            Some("poweroff")
        );
        assert_eq!(vm.parts[0].name, "witte");
        assert_eq!(vm.parts[0].footprint_bytes, 2100 * MB);
        assert_eq!(
            vm.parts[0]
                .action
                .as_ref()
                .and_then(|a| a.target.as_deref()),
            Some("witte")
        );
        assert!(
            vm.parts[1].action.is_none(),
            "shared DDEV services can't be stopped alone"
        );
    }

    #[test]
    fn container_vm_offers_no_poweroff_without_ddev_data() {
        let processes = vec![process(300, 1, ORBSTACK_VM)];
        let fp = footprints(&[(300, 6000 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        let vm = find(&groups, "containers");
        assert!(vm.action.is_none());
        assert!(vm.detail.is_none());
    }

    #[test]
    fn unowned_processes_fall_into_system() {
        let processes = vec![
            process(1, 0, "/sbin/launchd"),
            process(400, 1, "/usr/libexec/sysmond"),
        ];
        let fp = footprints(&[(1, 60 * MB), (400, 90 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        let system = find(&groups, "system");
        assert_eq!(system.footprint_bytes, 150 * MB);
        assert!(system.action.is_none());
    }

    #[test]
    fn folds_small_groups_into_one() {
        let processes = vec![
            process(500, 1, "/Applications/Slack.app/Contents/MacOS/Slack"),
            process(501, 1, "/Applications/Notes.app/Contents/MacOS/Notes"),
            process(502, 1, "/Applications/Music.app/Contents/MacOS/Music"),
        ];
        let fp = footprints(&[(500, 900 * MB), (501, 40 * MB), (502, 30 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].id, "app:Slack");
        assert_eq!(
            groups[0].action.as_ref().and_then(|a| a.target.as_deref()),
            Some("Slack")
        );
        let other = find(&groups, "other");
        assert_eq!(other.footprint_bytes, 70 * MB);
        assert_eq!(other.detail.as_deref(), Some("2 small groups"));
    }

    #[test]
    fn sorts_largest_first() {
        let processes = vec![
            process(600, 1, "/Applications/Slack.app/Contents/MacOS/Slack"),
            process(601, 1, PHPSTORM),
        ];
        let fp = footprints(&[(600, 900 * MB), (601, 3000 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        assert_eq!(groups[0].id, "app:PhpStorm");
    }

    #[test]
    fn falls_back_to_rss_without_a_footprint() {
        let mut slack = process(700, 1, "/Applications/Slack.app/Contents/MacOS/Slack");
        slack.rss_bytes = 500 * MB;
        let fp = HashMap::new();
        let groups = build(
            &[slack],
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        assert_eq!(find(&groups, "app:Slack").footprint_bytes, 500 * MB);
    }

    #[test]
    fn lists_the_largest_processes_as_parts() {
        let processes = vec![process(10, 1, CHROME), process(11, 10, CHROME_RENDERER)];
        let fp = footprints(&[(10, 400 * MB), (11, 900 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        let parts = &find(&groups, "app:Google Chrome").parts;
        assert_eq!(parts[0].name, "Google Chrome Helper (Renderer)");
        assert_eq!(parts[1].name, "Google Chrome");
    }

    #[test]
    fn never_offers_to_quit_finder_or_a_name_that_breaks_applescript() {
        assert!(!quit_target_is_safe("Finder"));
        assert!(!quit_target_is_safe("Evil\" to do shell script \"rm"));
        assert!(quit_target_is_safe("Slack"));
    }

    #[test]
    fn survives_a_parent_cycle() {
        let processes = vec![
            process(800, 801, "/usr/bin/a"),
            process(801, 800, "/usr/bin/b"),
        ];
        let fp = footprints(&[(800, 200 * MB), (801, 200 * MB)]);
        let groups = build(
            &processes,
            &Context {
                footprints: &fp,
                ..Default::default()
            },
        );
        assert_eq!(find(&groups, "system").footprint_bytes, 400 * MB);
    }

    fn container(name: &str, project: Option<&str>, ddev: bool, mem: u64) -> DockerContainer {
        DockerContainer {
            id: name.to_string(),
            name: name.to_string(),
            image: "img".to_string(),
            cpu_percent: 0.0,
            mem_bytes: mem,
            ddev_managed: ddev,
            ddev_project: project.map(str::to_string),
            compose_project: None,
        }
    }
}
