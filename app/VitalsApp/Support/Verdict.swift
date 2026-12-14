import SwiftUI

/// The one sentence at the top of the dropdown: is anything wrong, and if
/// so, which group is behind it and what can be done. Derived from the
/// report alone, so it's testable without a view.
struct Verdict: Equatable {
    enum Tone: Equatable {
        case calm
        case warning
        case critical

        var color: Color {
            switch self {
            case .calm: return .green
            case .warning: return .orange
            case .critical: return .red
            }
        }
    }

    let tone: Tone
    let title: String
    let text: String
    /// The group to open from the verdict, if it names one.
    let groupID: String?
    let groupName: String?
    let action: GroupAction?

    /// Growth below this isn't named as a cause, matching the core.
    static let notableGrowthBytes: Int64 = 512 * 1024 * 1024

    static func from(report: VitalsReport) -> Verdict {
        switch report.memory.pressureLevel {
        case .critical:
            return pressure(report, tone: .critical, title: "Memory pressure is critical",
                            text: "macOS may now end apps to recover memory.")
        case .warn:
            return pressure(report, tone: .warning, title: "Memory is getting tight",
                            text: "macOS reports memory pressure.")
        case .normal:
            return growth(report) ?? Verdict(
                tone: .calm, title: "All calm", text: "Nothing is slowing your Mac down.",
                groupID: nil, groupName: nil, action: nil
            )
        }
    }

    private static func pressure(_ report: VitalsReport, tone: Tone, title: String, text: String) -> Verdict {
        let finding = report.findings.first { $0.rule == "memory_pressure" }
        let target = report.groups.first { $0.id == finding?.group }
        let grower = topGrower(in: report.groups)
        let cause = grower.map { " \($0.name) grew by \(ByteFormat.gb(UInt64(max(0, $0.growthBytes ?? 0)))) in 10 min." } ?? ""
        return Verdict(
            tone: tone, title: title, text: text + cause,
            groupID: target?.id, groupName: target?.name, action: target?.action
        )
    }

    private static func growth(_ report: VitalsReport) -> Verdict? {
        let ids = report.findings.filter { $0.rule == "group_growth" }.compactMap(\.group)
        guard let group = report.groups.first(where: { ids.contains($0.id) }) else { return nil }
        return Verdict(
            tone: .warning,
            title: "\(group.name) is growing fast",
            text: "\(ByteFormat.growth(group.growthBytes)) in 10 min, now \(ByteFormat.gb(group.footprintBytes)). "
                + "Memory pressure is still normal.",
            groupID: group.id, groupName: group.name, action: group.action
        )
    }

    private static func topGrower(in groups: [MemoryGroup]) -> MemoryGroup? {
        groups
            .filter { ($0.growthBytes ?? 0) >= notableGrowthBytes }
            .max { ($0.growthBytes ?? 0) < ($1.growthBytes ?? 0) }
    }
}
