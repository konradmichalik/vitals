import SwiftUI

/// How full memory is, at a glance: the ring fills with what's in use,
/// the center says how much is left. The ring only takes a color when
/// macOS reports pressure — a full-looking ring on its own is normal on
/// macOS, where unused RAM works as file cache.
struct MemoryRing: View {
    let usedBytes: UInt64
    let totalBytes: UInt64
    let tone: Verdict.Tone

    private var fraction: Double {
        guard totalBytes > 0 else { return 0 }
        return min(1, Double(usedBytes) / Double(totalBytes))
    }

    private var ringColor: Color {
        tone == .calm ? .secondary : tone.color
    }

    var body: some View {
        ZStack {
            Circle()
                .stroke(Color.secondary.opacity(0.15), lineWidth: 7)
            Circle()
                .trim(from: 0, to: fraction)
                .stroke(ringColor, style: StrokeStyle(lineWidth: 7, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .animation(.easeOut(duration: 0.6), value: fraction)
            VStack(spacing: 0) {
                Text(ByteFormat.gbNumber(totalBytes > usedBytes ? totalBytes - usedBytes : 0))
                    .font(.system(size: 15, weight: .bold).monospacedDigit())
                    .foregroundStyle(tone == .calm ? Color.primary : tone.color)
                Text("GB left")
                    .font(.system(size: 9))
                    .foregroundStyle(.secondary)
            }
        }
        .frame(width: 60, height: 60)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(ByteFormat.gb(usedBytes)) of \(ByteFormat.gb(totalBytes)) memory in use")
    }
}
