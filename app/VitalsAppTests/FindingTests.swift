import XCTest
@testable import VitalsApp

final class FindingTests: XCTestCase {
    private func finding(_ rule: String, _ severity: Severity) -> Finding {
        Finding(rule: rule, severity: severity, message: rule, actions: [])
    }

    func testSortedBySeverityPutsCriticalBeforeWarnBeforeInfo() {
        let findings = [finding("a", .info), finding("b", .critical), finding("c", .warn)]
        let sorted = findings.sortedBySeverity()
        XCTAssertEqual(sorted.map(\.rule), ["b", "c", "a"])
    }

    func testSortedBySeverityPreservesOrderWithinTheSameSeverity() {
        let findings = [finding("a", .info), finding("b", .info), finding("c", .warn)]
        let sorted = findings.sortedBySeverity()
        XCTAssertEqual(sorted.map(\.rule), ["c", "a", "b"])
    }

    func testIDIsTheRuleForAFindingWithoutAGroup() {
        XCTAssertEqual(finding("memory_pressure", .warn).id, "memory_pressure")
    }

    /// Two groups growing at once are two alerts, each notified on its own.
    func testIDIncludesTheGroupSoPerGroupAlertsStayApart() {
        let first = Finding(rule: "group_growth", severity: .warn, message: "", actions: [], group: "app:PhpStorm")
        let second = Finding(rule: "group_growth", severity: .warn, message: "", actions: [], group: "containers")
        XCTAssertNotEqual(first.id, second.id)
    }
}
