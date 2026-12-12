<p align="center">
  <img src="vitals.svg" width="96" alt="Vitals Logo">
</p>

<h1 align="center">Vitals</h1>

<p align="center">
  What is eating your Mac's memory right now, and is it growing? A macOS menubar app and CLI that groups memory by DDEV project, IDE, agent session and app — and tells you which one to stop before the Mac freezes.
</p>

<p align="center">
  <a href="https://github.com/konradmichalik/vitals/actions/workflows/ci.yml"><img src="https://github.com/konradmichalik/vitals/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/macOS-14%2B-blue" alt="macOS 14+">
  <img src="https://img.shields.io/badge/license-MIT-green" alt="License">
</p>

---

> **Why another monitor?**
> Stats and iStat Menus show *metrics*; Spare and MemBar group memory by app. Vitals adds the parts of a dev Mac those leave out: the container VM with per-DDEV-project memory, Claude Code sessions with everything they spawned, PhpStorm with its agents — and what grew in the minutes before your Mac last froze.

> [!NOTE]
> Early development — expect rough edges and breaking changes.

## ✨ Features

- **Memory by group** — processes folded into the units you think in: the OrbStack VM with its DDEV projects, PhpStorm with its agents, each Claude Code session with its MCP servers, every other app with its helpers
- **Growth, not just size** — each group's change over the last 10 minutes, measured from a 30-minute history kept on disk
- **Two alerts, otherwise quiet** — a notification only when macOS reports memory pressure or a group grows more than 2 GB in 10 minutes, always naming the group behind it
- **Post-mortem after a freeze** — if the Mac stops while the app runs, the next launch shows what grew in the 10 minutes before
- **Silent checks** — Time Machine backing up container data, orphaned PhpStorm agents, broken DDEV projects: one row each, never a notification
- **One action per group** — stop a DDEV project, end an agent session, quit an app — always behind a confirmation
- **JSON contract** — `vitals --json` for scripts and agents

## 🔥 Installation

### Homebrew

**CLI** — <a href="https://github.com/konradmichalik/homebrew-tap"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fkonradmichalik.github.io%2Fhomebrew-tap%2Fbadges%2Fvitals-version.json&style=flat-square&logo=homebrew" alt="Homebrew version"></a> <a href="https://github.com/konradmichalik/homebrew-tap"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fkonradmichalik.github.io%2Fhomebrew-tap%2Fbadges%2Fvitals-downloads.json&style=flat-square&logo=homebrew" alt="Homebrew downloads"></a>

```sh
brew install konradmichalik/tap/vitals
```

**Menubar app** — <a href="https://github.com/konradmichalik/homebrew-tap"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fkonradmichalik.github.io%2Fhomebrew-tap%2Fbadges%2Fvitals-app-version.json&style=flat-square&logo=homebrew" alt="Homebrew version"></a> <a href="https://github.com/konradmichalik/homebrew-tap"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fkonradmichalik.github.io%2Fhomebrew-tap%2Fbadges%2Fvitals-app-downloads.json&style=flat-square&logo=homebrew" alt="Homebrew downloads"></a>

```sh
brew install --cask konradmichalik/tap/vitals-app
```

### Requirements

- macOS 14+
- Rust toolchain (`cargo`)
- Xcode + [XcodeGen](https://github.com/yonaskolb/XcodeGen) — only for the menubar app (below)

> Want to build from source instead? See below.

### Build from source

No Apple Developer account needed — see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for the ad-hoc signing setup.

```sh
cargo build --workspace
cargo test --workspace
```

## 💡 Usage

```sh
vitals            # memory by group with growth, alerts and checks
vitals --json     # machine-readable JSON (see schemaVersion in output)
vitals --last     # what grew before the last unclean shutdown the app recorded

# exit code reflects the highest alert: 0 none, 1 warn, 2 critical
```

Growth appears once a minute of history is recorded — run `vitals` again later, or
let the menubar app collect it in the background.

### Actions

```sh
vitals --fix poweroff
vitals --fix stop_project --target witte
vitals --fix kill_session --target 90548
vitals --fix quit_app --target Slack
vitals --fix kill_orphaned_agents --dry-run
vitals --fix stop_backup
vitals --fix add_exclusions
```

Every action asks for confirmation unless `actions.require_confirmation = false` is set
in `~/.vitals.toml` — there is no bulk "kill all" by design; each fix targets one
project, session, app or resource at a time. `quit_app` sends a normal quit request,
the same as Cmd-Q.

> [!TIP]
> Add `--dry-run` to any `--fix` action to preview what it would do without running it.

> [!WARNING]
> Setting `actions.require_confirmation = false` skips the interactive prompt for
> every fix, not just one — not recommended outside of scripting.

### Configuration

`~/.vitals.toml` is optional. The one threshold is how much a group may grow in 10
minutes before it raises an alert:

```toml
[thresholds]
growth_warn_gb = 2.0

[rules]
ignore = []   # e.g. ["group_growth"]
```

## 🖥️ Menubar app

```sh
cd app
make build   # xcodegen generate + cargo build (vitals-ffi) + xcodebuild
make test
make lint
```

The icon stays neutral until an alert fires, then turns amber or red. The dropdown shows
a verdict with a memory ring, the largest groups with their 10-minute trend and growth,
and any silent checks. A group opens to its 30-minute chart, its parts (DDEV projects,
largest processes) and its action. The clock button shows the last post-mortem.

In the background the app reads the pressure level every 2 seconds and memory by group
every 10; `docker stats`, `ddev list` and `tmutil` only run while the dropdown is open
or every five minutes for the checks.

## 🧑‍💻 Contributing

See [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) for workspace layout, adding a probe or
rule, and the JSON contract's versioning rules.

## 📜 License

MIT
