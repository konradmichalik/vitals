import XCTest
@testable import VitalsApp

final class VerdictTests: XCTestCase {
    private let gib = Int64(Fixtures.gib)
    private let poweroff = GroupAction(action: "poweroff", target: nil, label: "Power off")

    func testCalmWhenNothingFires() {
        let verdict = Verdict.from(report: Fixtures.report(groups: [Fixtures.group("app:Slack")]))
        XCTAssertEqual(verdict.tone, .calm)
        XCTAssertEqual(verdict.title, "All calm")
        XCTAssertNil(verdict.groupID)
    }

    func testPressureNamesTheGroupThatGrewMost() {
        let report = Fixtures.report(
            pressure: .warn,
            groups: [
                Fixtures.group("containers", name: "DDEV & containers", kind: .containers, gb: 6, growth: 3 * gib, action: poweroff),
                Fixtures.group("app:PhpStorm", name: "PhpStorm", kind: .ide, gb: 4, growth: gib),
            ],
            findings: [Finding(rule: "memory_pressure", severity: .warn, message: "", actions: ["poweroff"], group: "containers")]
        )
        let verdict = Verdict.from(report: report)
        XCTAssertEqual(verdict.tone, .warning)
        XCTAssertEqual(verdict.title, "Memory is getting tight")
        XCTAssertEqual(verdict.text, "macOS reports memory pressure. DDEV & containers grew by 3.0 GB in 10 min.")
        XCTAssertEqual(verdict.groupID, "containers")
        XCTAssertEqual(verdict.action, poweroff)
    }

    func testCriticalPressureWithoutAGrowerHasNoCauseSentence() {
        let report = Fixtures.report(pressure: .critical, groups: [Fixtures.group("system", kind: .system, growth: 0)])
        let verdict = Verdict.from(report: report)
        XCTAssertEqual(verdict.tone, .critical)
        XCTAssertEqual(verdict.text, "macOS may now end apps to recover memory.")
    }

    /// Growth alone raises a warning before macOS reports any pressure —
    /// the early signal the pressure level can't give.
    func testGrowthWithoutPressureIsAWarning() {
        let report = Fixtures.report(
            groups: [Fixtures.group("app:PhpStorm", name: "PhpStorm", kind: .ide, gb: 5, growth: 5 * gib / 2)],
            findings: [Finding(rule: "group_growth", severity: .warn, message: "", actions: [], group: "app:PhpStorm")]
        )
        let verdict = Verdict.from(report: report)
        XCTAssertEqual(verdict.tone, .warning)
        XCTAssertEqual(verdict.title, "PhpStorm is growing fast")
        XCTAssertEqual(verdict.text, "+2.5 GB in 10 min, now 5.0 GB. Memory pressure is still normal.")
        XCTAssertEqual(verdict.groupID, "app:PhpStorm")
    }
}
