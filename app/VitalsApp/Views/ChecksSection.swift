import SwiftUI

/// Silent checks: concrete problems with a known fix that never notify.
/// Each is one row with the fix next to it, or a way to the group the
/// fix lives in when it needs a target.
struct ChecksSection: View {
    let checks: [Finding]
    let onOpenGroup: (String) -> Void
    let onRun: (GroupAction, String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            SectionHeader(icon: "checklist", title: "Checks")
            VStack(spacing: 0) {
                ForEach(Array(checks.enumerated()), id: \.element.id) { index, check in
                    if index > 0 {
                        Divider().padding(.leading, 40)
                    }
                    row(check)
                }
            }
            .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
        }
    }

    private func row(_ check: Finding) -> some View {
        HStack(spacing: 8) {
            Image(systemName: CheckFix.symbol(for: check.rule))
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .frame(width: 22, height: 22)
                .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 6))
            Text(check.message)
                .font(.callout)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 4)
            fix(for: check)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .frame(minHeight: 42)
    }

    @ViewBuilder
    private func fix(for check: Finding) -> some View {
        if let action = CheckFix.action(for: check) {
            Button(action.label) { onRun(action, check.message) }
                .controlSize(.small)
        } else if let group = check.group {
            Button("Show") { onOpenGroup(group) }
                .controlSize(.small)
        }
    }
}

/// Which of a check's suggested actions can run straight from its row.
/// Only target-less actions qualify; one that needs a project or PID is
/// reached through the group it belongs to instead.
enum CheckFix {
    static func action(for check: Finding) -> GroupAction? {
        guard let name = check.actions.first(where: { ActionRunner.runnableActions.contains($0) }) else {
            return nil
        }
        return GroupAction(action: name, target: nil, label: label(for: name))
    }

    static func label(for action: String) -> String {
        switch action {
        case "add_exclusions": return "Exclude"
        case "stop_backup": return "Stop backup"
        case "kill_orphaned_agents": return "Quit"
        case "poweroff": return "Power off"
        default: return "Run"
        }
    }

    static func symbol(for rule: String) -> String {
        switch rule {
        case "backup_scanning_container_data", "backup_paths_not_excluded":
            return "clock.arrow.circlepath"
        case "orphaned_acp_agents":
            return "chevron.left.forwardslash.chevron.right"
        case "ddev_project_problems":
            return "shippingbox"
        default:
            return "exclamationmark.circle"
        }
    }
}
