import Charts
import SwiftUI

/// Every line uses the same weight, cap and join.
private let sparklineLineStyle = StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round)

private extension View {
    /// The chart-frame chrome — no axes/legend, and a domain that doesn't force 0 as the floor
    /// so small fluctuations in a narrow band (e.g. RAM hovering around
    /// 80%) are still visible as a real trend, not a near-flat line.
    func sparklineChartStyle() -> some View {
        chartXAxis(.hidden)
            .chartYAxis(.hidden)
            .chartYScale(domain: .automatic(includesZero: false))
            .chartLegend(.hidden)
    }
}

/// Compact, axis-less recent-trend line — a glance-only companion to the
/// numeric value next to it, not a standalone chart with its own labels.
/// Hovering reveals what a point actually means via `tooltip`, rather
/// than ambient per-point markers: a marker on every sample that's
/// currently in a sustained state (the common case) reads as visual
/// noise indistinguishable from an isolated spike, and nothing explains
/// what it means without already knowing the convention.
///
/// The hover indicator is drawn as a plain overlay positioned via
/// `proxy.position(forX:forY:)`, never as extra marks inside `Chart`
/// itself — conditionally adding marks there made `.chartYScale`
/// recompute the plot's domain between hovered/not-hovered, which
/// visibly shifted the whole line on every hover start/end.
struct Sparkline: View {
    let values: [Double]
    let color: Color
    var height: CGFloat = 24
    let tooltip: (Int) -> String

    @State private var hoveredIndex: Int?

    var body: some View {
        Chart {
            ForEach(Array(values.enumerated()), id: \.offset) { index, value in
                LineMark(x: .value("Sample", index), y: .value("Value", value))
                    .foregroundStyle(color)
                    .interpolationMethod(.catmullRom)
                    .lineStyle(sparklineLineStyle)
            }
        }
        .sparklineChartStyle()
        .chartOverlay { proxy in
            SparklineHoverOverlay(proxy: proxy, sampleCount: values.count, hoveredIndex: $hoveredIndex) { index in
                guard let y = proxy.position(forY: values[index]) else { return nil }
                return SparklineIndicator(points: [IndicatorPoint(y: y, color: color)], tooltip: tooltip(index))
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: height)
    }
}

private struct IndicatorPoint {
    let y: CGFloat
    let color: Color
}

private struct SparklineIndicator {
    let points: [IndicatorPoint]
    let tooltip: String
}

private struct SparklineTooltip: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.caption2)
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 4))
            .fixedSize()
    }
}

/// Hover-to-index mapping plus the actual indicator drawing (vertical
/// rule, dot(s), tooltip), all positioned in plain view coordinates
/// derived from the chart's own coordinate space — never as `Chart`
/// marks, so hovering can never change what the chart itself computes
/// to render.
private struct SparklineHoverOverlay: View {
    let proxy: ChartProxy
    let sampleCount: Int
    @Binding var hoveredIndex: Int?
    let indicator: (Int) -> SparklineIndicator?

    var body: some View {
        GeometryReader { geometry in
            let plotFrame = proxy.plotFrame.map { geometry[$0] }

            ZStack(alignment: .topLeading) {
                Rectangle()
                    .fill(.clear)
                    .contentShape(Rectangle())
                    .onContinuousHover { phase in
                        switch phase {
                        case .active(let location):
                            guard sampleCount > 0, let plotFrame else { return }
                            let x = location.x - plotFrame.origin.x
                            guard let rawIndex: Int = proxy.value(atX: x) else { return }
                            hoveredIndex = min(max(0, rawIndex), sampleCount - 1)
                        case .ended:
                            hoveredIndex = nil
                        }
                    }

                if let hoveredIndex, let plotFrame,
                   let x = proxy.position(forX: hoveredIndex),
                   let result = indicator(hoveredIndex) {
                    let originX = plotFrame.origin.x + x

                    Rectangle()
                        .fill(Color.secondary.opacity(0.3))
                        .frame(width: 1, height: plotFrame.height)
                        .position(x: originX, y: plotFrame.origin.y + plotFrame.height / 2)

                    ForEach(Array(result.points.enumerated()), id: \.offset) { _, point in
                        Circle()
                            .fill(point.color)
                            .frame(width: 5, height: 5)
                            .position(x: originX, y: plotFrame.origin.y + point.y)
                    }

                    let topY = plotFrame.origin.y + (result.points.map(\.y).min() ?? 0)
                    SparklineTooltip(text: result.tooltip)
                        .position(x: originX, y: max(10, topY - 14))
                }
            }
        }
    }
}
