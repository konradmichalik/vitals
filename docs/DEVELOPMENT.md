# Development

## Workspace layout

- `core/` — `vitals-core`, macOS-only at runtime. Probes shell out to system
  commands (`top`, `ps`, `sysctl`, `vm_stat`, `tmutil`, `ddev`, `docker`); parsing
  pitfalls are documented in each probe module's doc comment. `groups.rs` folds the
  process table into groups, `history.rs` keeps the last 30 minutes on disk, `rules.rs`
  turns both into alerts and checks. Everything except the probes is pure and runs
  (and is tested) on Linux too.
- `cli/` — the `vitals` binary. Flag parsing and output formatting only; no probe
  logic lives here.
- `app/` — SwiftUI menubar shell. `app/vitals-ffi` (a root-workspace Cargo
  member) links `vitals-core` directly and exposes it to Swift via a C ABI, rather than
  shelling out to the `vitals` binary — avoids double parsing and binary path
  resolution. `app/VitalsApp` is the SwiftUI target; `app/VitalsAppTests` its XCTest
  target. `app/project.yml` is the XcodeGen source of truth — never hand-edit
  `VitalsApp.xcodeproj`, regenerate it with `xcodegen generate` (or `make xcode`).

## Commands

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```

## Adding a probe

1. Add the raw parsing logic in `core/src/probes/<name>.rs`, matching an existing
   stub's shape (a small local struct for probe-specific raw data, a `pub fn` that
   returns `Result<T, VitalsError>`).
2. Write the fixture-based unit test first — capture real command output as a fixture
   rather than mocking the shell call.
3. Wire the result into the relevant `core/src/types.rs` JSON-contract struct once the
   probe is implemented.

If the data source can be slow or hang (talks to Docker, queries a backend service),
use `probes::shell::run_with_timeout` with an explicit timeout rather than the default
`run` — see `ddev.rs`/`docker.rs`. A monitoring tool that can hang forever is broken by
design; this was discovered the hard way when `ddev list` hung for minutes with a
stalled OrbStack backend. If a probe needs two commands joined by ID (`docker.rs`'s
`ps`+`stats`, `processes.rs`'s two `ps` calls), parse each into its own small struct and
merge afterwards rather than combining columns in one invocation.

Memory per process comes from `top -l 1 -stats pid,mem` (`footprint.rs`), not from
`ps`'s RSS: `top`'s MEM column is the physical footprint Activity Monitor shows, which
includes compressed memory. RSS undercounts exactly the processes macOS has already
squeezed into the compressor. If `top` fails, grouping falls back to RSS.

## JSON contract

`vitals --json` output is versioned via `SCHEMA_VERSION` in `core/src/types.rs`. Bump
it on any breaking field change — the menubar app and any other consumer depend on
this shape.

## Groups and history

`groups::build` walks each process's parent chain until something claims it: a confirmed
Claude Code session (so an agent's MCP servers count toward the session, not the
terminal hosting it), a PhpStorm ACP agent path (orphaned agents have `launchd` as their
parent), or the outermost `.app` bundle in the executable path. Unclaimed processes are
"system". Groups under 100 MB are folded into one `other` group. Each group carries at
most one action (`stop_project`, `kill_session`, `kill_orphaned_agents`, `poweroff`,
`quit_app`) with its target already filled in; browsers deliberately get none.

`history.rs` stores footprint per group id in
`~/Library/Application Support/vitals/history.json`: samples at least 8 s apart, the
last 30 minutes. Growth is the change from the oldest sample inside the last 10
minutes; below one minute of history it stays `null` rather than being guessed. The
file is written via a temporary file and rename, and a corrupt file starts a fresh
history instead of failing the report.

The app opens a session on launch and closes it on quit (`vitals_session_open` /
`vitals_session_close`). A session still open at the next launch means the Mac froze,
crashed or lost power; the samples before it become a `PostMortem` (what grew in the
last 10 minutes), stored as `lastIncident` and shown by the app and `vitals --last`.
The CLI never opens a session — on its own it can't tell a freeze from a normal quit.

## Rules

`core/src/rules.rs` has two kinds of finding:

- **Alerts** (`rules::alerts`) may notify, so there are only two: `memory_pressure`
  (echoes macOS's own pressure level and names the group that grew most) and
  `group_growth` (one finding per group that grew more than
  `thresholds.growth_warn_gb` in 10 minutes). Each carries the `group` it is about.
- **Checks** (`rules::checks`) are silent, only computed in a detailed report:
  `backup_scanning_container_data`, `backup_paths_not_excluded`,
  `orphaned_acp_agents`, `ddev_project_problems`. They show as rows in the dropdown and
  never notify.

`rules.ignore` silences either kind. Add a rule as another `fn -> Option<Finding>` with
a test in the same file; a contract test asserts every action a finding suggests is in
`ACTION_NAMES`.

## Config

`core/src/config.rs` loads `~/.vitals.toml`. All sections have `#[serde(default)]`, so
a partial or missing file falls back to sane defaults (`Config::default()`) — never add
a field without a default. Unknown keys are ignored, so configs written for the
earlier 13-rule version (`load_warn_factor`, `runaway_cpu_percent`, …) keep loading.

## Actions

`core/src/actions.rs` defines the `Action` enum and its `describe()` (pure,
used for `--dry-run` and confirmation prompts) and `execute()` (shells out for real).
`ACTION_NAMES` in the same module is the canonical list of names `--fix` accepts; it
backs both the CLI's unknown-action error message and a `rules.rs` contract test
asserting no rule can advertise an action that doesn't exist. Add a name there when
adding a variant. `quit_app` interpolates the app name into AppleScript, so
`Action::quit_app` refuses names containing `"` or `\` (and Finder) — the same check
`groups.rs` uses before offering the action at all.
The CLI (`cli/src/main.rs`) owns confirmation and `--target` parsing; `core` never
prompts or reads stdin. `vitals --fix <action> --yes` skips the interactive y/N prompt
— used by the menubar app after its own native confirmation dialog.

## Menubar app (app/)

`app/vitals-ffi/src/lib.rs` exposes:

- `vitals_collect(detailed)` — `report::collect` in light or detailed mode, recording a
  history sample; same JSON as `vitals --json`, including the
  `{"schemaVersion":...,"error":...}` failure form.
- `vitals_pressure_level()` — the macOS pressure level as `0`/`1`/`2` (`-1` if
  unreadable); one `sysctl`, cheap enough to poll every 2 s.
- `vitals_session_open()` / `vitals_session_close()` — session markers; open returns the
  previous session's post-mortem or `null`.
- `vitals_last_incident()` — the stored post-mortem or `null`.
- `vitals_free_string()` — frees every string the others return.

`build.rs` runs `cbindgen` on every build, writing the header straight to
`VitalsApp/Bridge/vitals.h` — generated, gitignored, excluded from SwiftLint, never
hand-edited.

Swift-side structure:
- `Models/VitalsReport.swift` — `Codable` structs mirroring the JSON contract 1:1. The
  group type is `MemoryGroup`, not `Group`, so it doesn't shadow SwiftUI's `Group`.
- `Bridge/VitalsBridge.swift` — the FFI calls; `decode(_:)` and `decodeIncident(_:)`
  are the pure, independently-testable JSON-handling half.
- `Models/AppState.swift` — two loops: the pressure level every 2 s (a rise triggers an
  immediate refresh) and a report every 10 s, light in the background and detailed
  while the dropdown is open or the checks are older than five minutes
  (`wantsDetail`, `pressureRose` — pure). `AppDelegate` calls `start()`/`stop()`; `init`
  starts nothing, so the test host never opens a session. `@MainActor` on the whole
  class means its pure static members must be `nonisolated` for synchronous tests.
- `Support/Verdict.swift` — the sentence at the top of the dropdown and the group it
  names, derived from the report alone.
- `Support/ByteFormat.swift`, `Support/GroupTrend.swift` — number formatting and the
  per-group footprint series the trend lines draw.
- `Support/ActionRunner.swift` — `buildArguments(action:target:)` is pure (always
  appends `--yes`); `run()` shells out to the located `vitals` binary via `Process`.
- `Support/TrafficLight.swift` — derives the icon tint from the highest-severity alert
  (no tint when none fire).
- `Views/` — `MenubarView` switches between `OverviewScreen` (verdict with
  `MemoryRing`, group list with `TrendLine`s, checks), `GroupScreen` and
  `IncidentScreen`.

Every pure function above has a matching XCTest in `VitalsAppTests/` (shared builders
in `Fixtures.swift`). `xcodebuild -project VitalsApp.xcodeproj -scheme VitalsApp test`
(or `make test`) runs the suite; a plain build does not.

`Support/FindingAlertTransition.swift` tracks a *severity per alert* (keyed by
`Finding.id`, which includes the group for `group_growth`) between polls; `AppState`
notifies on the transition into warn *or* critical, never while one persists, and
always updates its tracked map even with notifications turned off (otherwise
re-enabling them would treat every alert already firing as new). Checks never notify.
`Support/AppNotifier.swift` is the untested `UNUserNotificationCenter` pass-through
(real side effects, same rationale as `LaunchAtLogin`) and owns the `alertStorageKey`
`@AppStorage` key; `Support/AppDelegate.swift` owns the permission request and
delegate registration.

### Code signing without an Apple Developer account

This project has no Apple ID and will ship via Homebrew, not the App Store — mirroring
`cc-usage-bar`/Spark's approach, which ships ad-hoc signed with no `DEVELOPMENT_TEAM` at
all. `app/project.yml` sets `CODE_SIGN_IDENTITY: "-"` and `CODE_SIGNING_REQUIRED: NO`
explicitly rather than relying on Xcode's automatic per-machine signing (which requires a
signed-in Apple ID to mint a certificate).

Two gotchas discovered getting `UNUserNotificationCenter` working under this setup:

- Xcode's Debug-only "build the app as a dylib behind a stub executor" optimization
  (faster incremental builds) breaks `UNUserNotificationCenter`'s bundle-identity
  resolution — it crashed on every launch with "could not determine bundleIdentifier"
  even though an identically ad-hoc-signed **Release** build ran fine. Set via
  `ENABLE_DEBUG_DYLIB: NO` in `project.yml`.
- Separately, `xcodebuild test` hosts the app in a process that still can't resolve a
  bundle identity for `UNUserNotificationCenter`, regardless of the above — confirmed a
  test-runner-only artifact by launching the same Debug/Release builds directly via
  `open`, which never crashed. `AppDelegate` checks
  `ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil` and skips
  notification setup entirely under test, rather than working around the crash some
  other way.
