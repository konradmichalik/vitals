import XCTest
@testable import VitalsApp

final class GroupTrendTests: XCTestCase {
    func testAppendsEachGroupsFootprint() {
        let trends = GroupTrend.appending([Fixtures.group("a", gb: 2)], to: ["a": [1]])
        XCTAssertEqual(trends["a"], [1, Double(2 * Fixtures.gib)])
    }

    func testDropsGroupsThatAreGone() {
        let trends = GroupTrend.appending([Fixtures.group("a")], to: ["a": [1], "gone": [1, 2]])
        XCTAssertNil(trends["gone"])
    }

    func testKeepsAtMostHalfAnHour() {
        let full = Array(repeating: 1.0, count: GroupTrend.maxPoints)
        let trends = GroupTrend.appending([Fixtures.group("a", gb: 3)], to: ["a": full])
        XCTAssertEqual(trends["a"]?.count, GroupTrend.maxPoints)
        XCTAssertEqual(trends["a"]?.last, Double(3 * Fixtures.gib))
    }
}
