import SwiftUI

/// The dropdown's first screen, answering three questions top to bottom:
/// is anything wrong (verdict), who holds the memory and is it growing
/// (list), and is there a known problem waiting (checks).
struct OverviewScreen: View {
    let report: VitalsReport
    let checks: [Finding]
    let trends: [String: [Double]]
    let onOpenGroup: (String) -> Void
    let onRun: (GroupAction, String) -> Void

    /// Eight rows fit the popover without scrolling; the core already
    /// folds everything small into one group.
    private static let maxRows = 8

    private var verdict: Verdict { .from(report: report) }

    private var growingIDs: Set<String> {
        Set(report.findings.filter { $0.rule == "group_growth" }.compactMap(\.group))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VerdictCard(memory: report.memory, verdict: verdict, onOpenGroup: onOpenGroup, onRun: onRun)
            consumers
            if !checks.isEmpty {
                ChecksSection(checks: checks, onOpenGroup: onOpenGroup, onRun: onRun)
            }
        }
    }

    private var consumers: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                SectionHeader(icon: "memorychip", title: "Memory by group")
                Spacer()
                Text(report.historySeconds >= 60 ? "last 10 min" : "collecting history…")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            VStack(spacing: 0) {
                ForEach(Array(report.groups.prefix(Self.maxRows).enumerated()), id: \.element.id) { index, group in
                    if index > 0 {
                        Divider().padding(.leading, 40)
                    }
                    GroupRow(
                        group: group,
                        trend: trends[group.id] ?? [],
                        isGrowing: growingIDs.contains(group.id),
                        isCulprit: group.id == verdict.groupID,
                        onOpen: { onOpenGroup(group.id) }
                    )
                }
            }
            .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
        }
    }
}

struct VerdictCard: View {
    let memory: MemoryInfo
    let verdict: Verdict
    let onOpenGroup: (String) -> Void
    let onRun: (GroupAction, String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                MemoryRing(usedBytes: memory.usedBytes, totalBytes: memory.totalBytes, tone: verdict.tone)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verdict.title)
                        .font(.headline)
                    Text(verdict.text)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            HStack(spacing: 12) {
                Label("\(ByteFormat.gb(memory.usedBytes)) in use", systemImage: "circle.fill")
                    .labelStyle(LegendLabelStyle(color: verdict.tone == .calm ? .secondary : verdict.tone.color))
                Spacer()
                Text("Swap \(ByteFormat.gb(memory.swapUsedBytes))")
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .monospacedDigit()
            if verdict.tone != .calm, let groupID = verdict.groupID {
                actions(groupID: groupID)
            }
        }
        .padding(12)
        .background(verdict.tone.color.opacity(verdict.tone == .calm ? 0.06 : 0.12), in: RoundedRectangle(cornerRadius: 12))
    }

    private func actions(groupID: String) -> some View {
        HStack(spacing: 8) {
            if let action = verdict.action, let name = verdict.groupName {
                Button("\(action.label) \(name)") { onRun(action, name) }
                    .buttonStyle(.borderedProminent)
            }
            Button("Show") { onOpenGroup(groupID) }
                .buttonStyle(.bordered)
        }
        .controlSize(.regular)
    }
}

/// A small colored dot in front of a legend entry.
struct LegendLabelStyle: LabelStyle {
    let color: Color

    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 5) {
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
            configuration.title
        }
    }
}
