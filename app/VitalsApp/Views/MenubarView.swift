import SwiftUI

struct MenubarView: View {
    @EnvironmentObject private var appState: AppState
    @State private var screen: Screen = .overview
    @State private var pendingAction: PendingAction?

    enum Screen: Equatable {
        case overview
        case group(String)
        case incident
    }

    struct PendingAction: Identifiable {
        let action: GroupAction
        let subject: String

        var id: String { "\(action.action)-\(action.target ?? "")" }

        var command: String {
            ActionRunner.buildArguments(action: action.action, target: action.target)
                .filter { $0 != "--yes" }
                .joined(separator: " ")
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            content
                .padding(12)
            Divider()
            footer
        }
        .frame(width: 380)
        // NSPopover has no opaque backing of its own — without this the
        // desktop shows through the card tints below.
        .background(Color(nsColor: .windowBackgroundColor))
        .alert(item: $pendingAction) { pending in
            Alert(
                title: Text("\(pending.action.label)?"),
                message: Text("\(pending.subject)\n\nThis runs `vitals \(pending.command)`."),
                primaryButton: .destructive(Text(pending.action.label)) { run(pending.action) },
                secondaryButton: .cancel()
            )
        }
    }

    private var header: some View {
        HStack(spacing: 6) {
            if screen == .overview {
                Image("VitalsIcon")
                    .resizable()
                    .renderingMode(.template)
                    .frame(width: 16, height: 16)
                    .foregroundStyle(.secondary)
                Text("Vitals")
                    .font(.headline)
                if let report = appState.report {
                    StatusPill(text: TrafficLight.statusLabel(for: report.findings), color: TrafficLight.from(findings: report.findings).color)
                }
            } else {
                Button {
                    screen = .overview
                } label: {
                    Image(systemName: "chevron.left")
                }
                .buttonStyle(.plain)
                .help("Back")
                Text(title)
                    .font(.headline)
                    .lineLimit(1)
            }
            Spacer()
            Button {
                screen = screen == .incident ? .overview : .incident
            } label: {
                Image(systemName: "clock.arrow.circlepath")
                    .foregroundStyle(screen == .incident ? Color.primary : Color.secondary)
            }
            .buttonStyle(.plain)
            .help("Last unclean shutdown")
            // The status item has no app menu, so there's no automatic
            // Cmd+, path to Settings — SettingsLink is the explicit opener.
            SettingsLink {
                Image(systemName: "gearshape")
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
        .padding(12)
    }

    private var title: String {
        switch screen {
        case .overview: return "Vitals"
        case .incident: return "Last unclean shutdown"
        case .group(let id): return appState.report?.groups.first { $0.id == id }?.name ?? "Group"
        }
    }

    @ViewBuilder
    private var content: some View {
        if let error = appState.lastError, appState.report == nil {
            Text(message(for: error))
                .font(.callout)
                .foregroundStyle(.secondary)
        } else if let report = appState.report {
            screenView(report)
        } else {
            ProgressView()
                .frame(maxWidth: .infinity)
                .padding(24)
        }
    }

    @ViewBuilder
    private func screenView(_ report: VitalsReport) -> some View {
        switch screen {
        case .overview:
            OverviewScreen(
                report: report,
                checks: appState.checks,
                trends: appState.trends,
                onOpenGroup: { screen = .group($0) },
                onRun: confirm
            )
        case .incident:
            IncidentScreen(incident: appState.incident)
        case .group(let id):
            if let group = report.groups.first(where: { $0.id == id }) {
                GroupScreen(
                    group: group,
                    trend: appState.trends[id] ?? [],
                    isGrowing: report.findings.contains { $0.rule == "group_growth" && $0.group == id },
                    onRun: confirm
                )
            } else {
                Text("This group isn't running any more.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func message(for error: VitalsCollectError) -> String {
        switch error {
        case .nullPointer, .invalidUTF8, .malformed:
            return "vitals-ffi returned an unexpected response."
        case .reported(let message):
            return message
        }
    }

    /// Refresh + "updated Xs ago" on the left so it's clear the data is
    /// live, quit on the right.
    private var footer: some View {
        HStack {
            Button {
                Task { await appState.refresh() }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "arrow.clockwise")
                    if let lastUpdated = appState.lastUpdated {
                        Text("Updated ").font(.caption) + Text(lastUpdated, style: .relative).font(.caption)
                    } else {
                        Text("Updating…").font(.caption)
                    }
                }
                .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)

            Spacer()

            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Image(systemName: "power")
            }
            .buttonStyle(.plain)
            .help("Quit Vitals")
        }
        .padding(12)
    }

    private func confirm(_ action: GroupAction, subject: String) {
        pendingAction = PendingAction(action: action, subject: subject)
    }

    private func run(_ action: GroupAction) {
        Task.detached(priority: .userInitiated) {
            let result = ActionRunner.run(action: action.action, target: action.target)
            let message: String
            let kind: AppNotifier.Kind
            switch result {
            case .success(let output):
                message = output.isEmpty ? "Done: \(action.label)" : output
                kind = .success
            case .failure(let error):
                message = error.message
                kind = .failure
            }
            // A notification rather than inline text: actions run detached
            // and the dropdown is very likely closed by the time they finish.
            await AppNotifier.notify(id: "action-\(action.action)", title: "Vitals", body: message, kind: kind)
            await appState.refresh()
        }
    }
}
