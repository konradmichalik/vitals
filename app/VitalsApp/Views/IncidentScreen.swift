import SwiftUI

/// What grew in the minutes before the last time the Mac stopped without
/// Vitals quitting cleanly — a freeze, a crash or a forced restart.
struct IncidentScreen: View {
    let incident: PostMortem?

    var body: some View {
        if let incident {
            report(incident)
        } else {
            VStack(alignment: .leading, spacing: 6) {
                Label("No unclean shutdown recorded", systemImage: "checkmark.circle")
                    .font(.headline)
                Text(
                    "If your Mac freezes, crashes or loses power while Vitals runs, "
                        + "this shows what grew in the 10 minutes before."
                )
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func report(_ incident: PostMortem) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(incident.pressureLevel == .critical ? "Memory ran out" : "Your Mac stopped unexpectedly")
                    .font(.headline)
                Text("\(IncidentScreen.formatted(incident.endedAt)), \(pressureSentence(incident.pressureLevel))")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .background(Color.red.opacity(0.12), in: RoundedRectangle(cornerRadius: 12))

            if incident.grew.isEmpty {
                Text("Nothing grew noticeably in the minutes before.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                growth(incident)
            }
        }
    }

    private func growth(_ incident: PostMortem) -> some View {
        let largest = Double(incident.grew.map(\.growthBytes).max() ?? 1)
        return VStack(alignment: .leading, spacing: 6) {
            SectionHeader(icon: "arrow.up.right", title: "Grew in the \(max(1, incident.windowSeconds / 60)) min before")
            VStack(spacing: 0) {
                ForEach(Array(incident.grew.enumerated()), id: \.element.id) { index, entry in
                    if index > 0 {
                        Divider()
                    }
                    GrowthBarRow(entry: entry, share: largest > 0 ? Double(entry.growthBytes) / largest : 0)
                }
            }
            .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 10))
        }
    }

    private func pressureSentence(_ level: PressureLevel) -> String {
        switch level {
        case .critical: return "memory pressure was critical."
        case .warn: return "memory pressure was elevated."
        case .normal: return "memory pressure was normal at the last reading."
        }
    }

    static func formatted(_ iso: String) -> String {
        guard let date = ISO8601DateFormatter().date(from: iso) else { return iso }
        return date.formatted(date: .abbreviated, time: .shortened)
    }
}

/// A growth entry whose background fills in proportion to the largest
/// one, so the biggest contributor reads first.
struct GrowthBarRow: View {
    let entry: GroupGrowth
    let share: Double

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 1) {
                Text(entry.name)
                    .lineLimit(1)
                Text("now \(ByteFormat.gb(entry.footprintBytes))")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Text(ByteFormat.growth(entry.growthBytes))
                .font(.callout.weight(.semibold))
                .foregroundStyle(.orange)
                .monospacedDigit()
        }
        .padding(.horizontal, 10)
        .frame(minHeight: 44)
        .background(alignment: .leading) {
            GeometryReader { proxy in
                Color.orange.opacity(0.12)
                    .frame(width: proxy.size.width * min(1, max(0, share)))
            }
        }
    }
}
