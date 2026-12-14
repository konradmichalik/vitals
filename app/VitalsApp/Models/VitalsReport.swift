import Foundation

/// Mirrors the JSON contract emitted by `vitals-core` (see
/// core/src/types.rs, schema version 4). Property names match the JSON's
/// camelCase keys exactly, so no `CodingKeys` are needed.
struct VitalsReport: Codable {
    let schemaVersion: UInt32
    let timestamp: String
    /// False for the background poll: `checks` is nil and container
    /// groups have no per-project parts.
    let detailed: Bool
    let memory: MemoryInfo
    /// Largest first.
    let groups: [MemoryGroup]
    /// Seconds of history behind `MemoryGroup.growthBytes`.
    let historySeconds: UInt64
    /// Alerts — the only findings that may notify.
    let findings: [Finding]
    /// Silent checks, nil when `detailed` is false.
    let checks: [Finding]?
}

enum PressureLevel: String, Codable, Equatable, Comparable {
    case normal
    case warn
    case critical

    private var rank: Int {
        switch self {
        case .normal: return 0
        case .warn: return 1
        case .critical: return 2
        }
    }

    static func < (lhs: PressureLevel, rhs: PressureLevel) -> Bool {
        lhs.rank < rhs.rank
    }
}

struct MemoryInfo: Codable {
    let pressureLevel: PressureLevel
    let totalBytes: UInt64
    let usedBytes: UInt64
    let compressorBytes: UInt64
    let swapUsedBytes: UInt64
}

enum GroupKind: String, Codable {
    case containers
    case ide
    case agent
    case browser
    case app
    case system

    var symbolName: String {
        switch self {
        case .containers: return "shippingbox"
        case .ide: return "chevron.left.forwardslash.chevron.right"
        case .agent: return "sparkles"
        case .browser: return "globe"
        case .app: return "square.grid.2x2"
        case .system: return "cpu"
        }
    }
}

/// Named `MemoryGroup` rather than `Group` so it doesn't shadow SwiftUI's
/// `Group` anywhere in the app.
struct MemoryGroup: Codable, Identifiable {
    let id: String
    let kind: GroupKind
    let name: String
    let detail: String?
    let footprintBytes: UInt64
    /// Change over the last 10 minutes; nil without enough history.
    let growthBytes: Int64?
    let processCount: UInt32
    let action: GroupAction?
    let parts: [GroupPart]
}

/// One `vitals --fix` invocation, with its target already resolved.
struct GroupAction: Codable, Equatable {
    let action: String
    let target: String?
    let label: String
}

struct GroupPart: Codable, Identifiable {
    let name: String
    let footprintBytes: UInt64
    let action: GroupAction?

    var id: String { name }
}

/// What grew before the last unclean shutdown (see core/src/history.rs).
struct PostMortem: Codable, Equatable {
    let endedAt: String
    let pressureLevel: PressureLevel
    let windowSeconds: UInt64
    let grew: [GroupGrowth]
}

struct GroupGrowth: Codable, Equatable, Identifiable {
    let name: String
    let footprintBytes: UInt64
    let growthBytes: Int64

    var id: String { name }
}

/// Order matches `core/src/types.rs`'s derive(Ord) — declaration order
/// info < warn < critical — so `max()` picks the right color.
enum Severity: String, Codable, Comparable {
    case info
    case warn
    case critical

    private var rank: Int {
        switch self {
        case .info: return 0
        case .warn: return 1
        case .critical: return 2
        }
    }

    static func < (lhs: Severity, rhs: Severity) -> Bool {
        lhs.rank < rhs.rank
    }
}

struct Finding: Codable, Identifiable {
    let rule: String
    let severity: Severity
    let message: String
    let actions: [String]
    /// The group this finding is about. `var` so the memberwise
    /// initializer defaults it to nil.
    var group: String?

    /// Several `group_growth` findings fire at once, one per group, so
    /// the rule alone isn't unique.
    var id: String { group.map { "\(rule):\($0)" } ?? rule }
}

extension [Finding] {
    /// `enumerated()` breaks ties by original position so same-severity
    /// findings don't reshuffle between refreshes. `Array.sorted` isn't
    /// guaranteed stable on its own.
    func sortedBySeverity() -> [Finding] {
        enumerated()
            .sorted { lhs, rhs in
                lhs.element.severity != rhs.element.severity
                    ? lhs.element.severity > rhs.element.severity
                    : lhs.offset < rhs.offset
            }
            .map(\.element)
    }
}

/// The `{"schemaVersion":...,"error":...}` shape the FFI returns on
/// failure (see app/vitals-ffi/src/lib.rs's `error_json`).
struct VitalsAPIError: Codable {
    let schemaVersion: UInt32
    let error: String
}
