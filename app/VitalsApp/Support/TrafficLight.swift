import SwiftUI

/// The menu bar state, derived from the highest-severity alert: green
/// (neutral icon) unless memory pressure or a fast-growing group raises
/// a warning or critical alert. Silent checks never reach it.
enum TrafficLight: Equatable {
    case green
    case yellow
    case red

    static func from(findings: [Finding]) -> TrafficLight {
        guard let highest = findings.map(\.severity).max() else { return .green }
        switch highest {
        case .critical: return .red
        case .warn: return .yellow
        case .info: return .green
        }
    }

    var color: Color {
        switch self {
        case .green: return .green
        // Plain yellow is illegible as text (the status pill) and washes
        // out as a tint on the menu bar icon.
        case .yellow: return .orange
        case .red: return .red
        }
    }

    /// The menu bar icon's hover tooltip, so a tinted icon explains
    /// itself without opening the dropdown.
    static func tooltip(for findings: [Finding]) -> String {
        guard !findings.isEmpty else { return "Vitals — all calm" }

        let highest: String
        switch findings.map(\.severity).max() {
        case .critical: highest = "critical"
        case .warn: highest = "warning"
        case .info, nil: highest = "info"
        }

        return "Vitals — \(findings.count) alert(s), highest: \(highest)"
    }

    /// A short header pill (next to "Vitals" in the dropdown title,
    /// mirroring Spark's plan-name pill next to its app name).
    static func statusLabel(for findings: [Finding]) -> String {
        guard !findings.isEmpty else { return "All calm" }
        return "\(findings.count) alert\(findings.count == 1 ? "" : "s")"
    }
}
