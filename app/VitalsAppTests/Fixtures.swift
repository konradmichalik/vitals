@testable import VitalsApp

/// Builders for the schema-4 report, so each test only spells out the
/// fields it's about.
enum Fixtures {
    static let gib: UInt64 = 1024 * 1024 * 1024

    static func group(
        _ id: String,
        name: String? = nil,
        kind: GroupKind = .app,
        gb: UInt64 = 1,
        growth: Int64? = nil,
        action: GroupAction? = nil
    ) -> MemoryGroup {
        MemoryGroup(
            id: id,
            kind: kind,
            name: name ?? id,
            detail: nil,
            footprintBytes: gb * gib,
            growthBytes: growth,
            processCount: 1,
            action: action,
            parts: []
        )
    }

    static func report(
        pressure: PressureLevel = .normal,
        groups: [MemoryGroup] = [],
        findings: [Finding] = [],
        checks: [Finding]? = nil
    ) -> VitalsReport {
        VitalsReport(
            schemaVersion: 4,
            timestamp: "2026-12-12T18:00:00Z",
            detailed: checks != nil,
            memory: MemoryInfo(
                pressureLevel: pressure,
                totalBytes: 24 * gib,
                usedBytes: 21 * gib,
                compressorBytes: 4 * gib,
                swapUsedBytes: 3 * gib
            ),
            groups: groups,
            historySeconds: 600,
            findings: findings,
            checks: checks
        )
    }
}
