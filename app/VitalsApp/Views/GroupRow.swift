import SwiftUI

/// One consumer in the overview list: what it is, how much it holds, and
/// where that's heading over the last 10 minutes.
struct GroupRow: View {
    let group: MemoryGroup
    let trend: [Double]
    let isGrowing: Bool
    let isCulprit: Bool
    let onOpen: () -> Void

    /// The last 10 minutes of points at the 10 s poll interval.
    private static let trendPoints = 60

    private var growthColor: Color {
        if isGrowing { return .orange }
        if (group.growthBytes ?? 0) <= -ByteFormat.steadyBytes { return .blue }
        return .secondary
    }

    var body: some View {
        Button(action: onOpen) {
            HStack(spacing: 8) {
                Image(systemName: group.kind.symbolName)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .frame(width: 22, height: 22)
                    .background(Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 6))
                VStack(alignment: .leading, spacing: 1) {
                    Text(group.name)
                        .fontWeight(isCulprit ? .semibold : .regular)
                        .lineLimit(1)
                    if let detail = group.detail {
                        Text(detail)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                TrendLine(values: Array(trend.suffix(Self.trendPoints)), color: isGrowing ? .orange : .secondary)
                VStack(alignment: .trailing, spacing: 1) {
                    Text(ByteFormat.gb(group.footprintBytes))
                        .fontWeight(isCulprit ? .semibold : .regular)
                    Text(ByteFormat.growth(group.growthBytes))
                        .font(.caption.weight(isGrowing ? .semibold : .regular))
                        .foregroundStyle(growthColor)
                }
                .monospacedDigit()
                .frame(minWidth: 58, alignment: .trailing)
                Image(systemName: "chevron.right")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(.tertiary)
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            "\(group.name), \(ByteFormat.gb(group.footprintBytes)), \(ByteFormat.growth(group.growthBytes)) in 10 minutes"
        )
    }
}
