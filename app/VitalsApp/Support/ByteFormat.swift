import Foundation

/// The two number formats the dropdown shows everywhere: a footprint and
/// its change over 10 minutes. One place, so the list, the group screen
/// and the post-mortem can't drift apart.
enum ByteFormat {
    private static let bytesPerGB = 1024.0 * 1024.0 * 1024.0
    /// Changes smaller than this read as "steady", not as noise.
    static let steadyBytes: Int64 = 50 * 1024 * 1024

    static func gb(_ bytes: UInt64) -> String {
        String(format: "%.1f GB", Double(bytes) / bytesPerGB)
    }

    static func gbNumber(_ bytes: UInt64) -> String {
        String(format: "%.1f", Double(bytes) / bytesPerGB)
    }

    static func growth(_ bytes: Int64?) -> String {
        guard let bytes else { return "–" }
        if abs(bytes) < steadyBytes { return "steady" }
        let magnitude = gb(UInt64(abs(bytes)))
        return bytes > 0 ? "+\(magnitude)" : "−\(magnitude)"
    }
}
