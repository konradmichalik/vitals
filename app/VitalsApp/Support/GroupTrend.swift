import Foundation

/// Footprint per group over the last 30 minutes, as the app saw it while
/// polling — what the list's trend lines and the group chart draw. The
/// history file in the core holds the same window, but reading it back
/// through FFI every poll would cost more than keeping it here.
enum GroupTrend {
    /// 30 minutes at the 10 s poll interval.
    static let maxPoints = 180

    static func appending(
        _ groups: [MemoryGroup],
        to trends: [String: [Double]]
    ) -> [String: [Double]] {
        var next: [String: [Double]] = [:]
        for group in groups {
            var points = trends[group.id] ?? []
            points.append(Double(group.footprintBytes))
            if points.count > maxPoints {
                points.removeFirst(points.count - maxPoints)
            }
            next[group.id] = points
        }
        // Groups that vanished (a quit app, an ended session) are dropped
        // with the poll that no longer sees them.
        return next
    }
}
