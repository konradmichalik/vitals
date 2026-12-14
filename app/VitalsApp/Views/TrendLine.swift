import SwiftUI

/// A small axis-less line of a group's footprint over the last minutes.
/// Shapes rather than `Charts` here: one per list row, redrawn every
/// poll, and none of them needs hover or axes.
struct TrendLine: View {
    let values: [Double]
    let color: Color

    var body: some View {
        TrendShape(values: values)
            .stroke(color, style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round))
            .frame(width: 48, height: 18)
            .accessibilityHidden(true)
    }
}

struct TrendShape: Shape {
    let values: [Double]
    /// A flat group must look flat: without a floor on the span, a
    /// wobble of a few megabytes would fill the whole height and read
    /// like a spike.
    static let minimumSpan: Double = 1024 * 1024 * 1024

    func path(in rect: CGRect) -> Path {
        var path = Path()
        guard values.count > 1, let low = values.min(), let high = values.max() else {
            path.move(to: CGPoint(x: rect.minX, y: rect.midY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
            return path
        }
        let span = max(high - low, Self.minimumSpan)
        let mid = (high + low) / 2
        let step = rect.width / CGFloat(values.count - 1)
        for (index, value) in values.enumerated() {
            let y = rect.midY - CGFloat((value - mid) / span) * (rect.height - 2)
            let point = CGPoint(x: rect.minX + CGFloat(index) * step, y: y)
            if index == 0 {
                path.move(to: point)
            } else {
                path.addLine(to: point)
            }
        }
        return path
    }
}
