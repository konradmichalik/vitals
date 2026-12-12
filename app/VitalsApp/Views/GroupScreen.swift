import SwiftUI

/// One group opened from the list: its footprint over the last half
/// hour, what it's made of, and what can be done about it.
struct GroupScreen: View {
    let group: MemoryGroup
    let trend: [Double]
    let isGrowing: Bool
    let onRun: (GroupAction, String) -> Void

    private var lineColor: Color {
        if isGrowing { return .orange }
        if (group.growthBytes ?? 0) <= -ByteFormat.steadyBytes { return .blue }
        return .secondary
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            summary
            chart
            if !group.parts.isEmpty {
                parts
            }
            if group.kind == .containers {
                Text("Project figures come from inside the VM. They show how its memory is split, they don't add up to it.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var summary: some View {
        HStack(alignment: .bottom) {
            VStack(alignment: .leading, spacing: 2) {
                Label(group.detail ?? "\(group.processCount) processes", systemImage: group.kind.symbolName)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(ByteFormat.gb(group.footprintBytes))
                        .font(.system(size: 26, weight: .bold))
                    Text(growthText)
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(lineColor)
                }
                .monospacedDigit()
            }
            Spacer()
            if let action = group.action {
                Button(action.label) { onRun(action, group.name) }
                    .buttonStyle(.borderedProminent)
            }
        }
    }

    private var growthText: String {
        let growth = ByteFormat.growth(group.growthBytes)
        return group.growthBytes == nil || growth == "steady" ? growth : "\(growth) in 10 min"
    }

    @ViewBuilder
    private var chart: some View {
        if trend.count > 1 {
            VStack(alignment: .leading, spacing: 2) {
                Sparkline(values: trend.map { $0 / 1_073_741_824 }, color: lineColor, height: 48) { index in
                    let minutes = (trend.count - 1 - index) * Int(AppState.pollInterval) / 60
                    let value = ByteFormat.gb(UInt64(trend[index]))
                    return minutes == 0 ? "\(value) · now" : "\(value) · \(minutes) min ago"
                }
                Text("Since the dropdown last saw it, up to 30 min")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            }
        }
    }

    private var parts: some View {
        VStack(alignment: .leading, spacing: 6) {
            SectionHeader(icon: "square.stack.3d.up", title: group.kind == .containers ? "Projects" : "Largest processes")
            VStack(spacing: 0) {
                ForEach(Array(group.parts.enumerated()), id: \.element.id) { index, part in
                    if index > 0 {
                        Divider().padding(.leading, 10)
                    }
                    row(part)
                }
            }
            .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
        }
    }

    private func row(_ part: GroupPart) -> some View {
        HStack(spacing: 8) {
            Text(part.name)
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer(minLength: 4)
            Text(ByteFormat.gb(part.footprintBytes))
                .monospacedDigit()
                .foregroundStyle(.secondary)
            if let action = part.action {
                Button(action.label) { onRun(action, part.name) }
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, 10)
        .frame(minHeight: 36)
    }
}
