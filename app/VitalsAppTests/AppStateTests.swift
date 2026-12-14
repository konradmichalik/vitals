import XCTest
@testable import VitalsApp

final class AppStateTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_000_000)

    func testWantsDetailWhileTheDropdownIsOpen() {
        XCTAssertTrue(AppState.wantsDetail(popoverOpen: true, lastChecksAt: now, now: now))
    }

    func testWantsDetailBeforeTheFirstChecks() {
        XCTAssertTrue(AppState.wantsDetail(popoverOpen: false, lastChecksAt: nil, now: now))
    }

    /// `docker stats` and `ddev list` take seconds; in the background
    /// they only run often enough to keep the silent checks current.
    func testStaysLightInTheBackgroundWhileChecksAreFresh() {
        let recent = now.addingTimeInterval(-60)
        XCTAssertFalse(AppState.wantsDetail(popoverOpen: false, lastChecksAt: recent, now: now))
    }

    func testWantsDetailOnceChecksAreStale() {
        let stale = now.addingTimeInterval(-AppState.checksMaxAge)
        XCTAssertTrue(AppState.wantsDetail(popoverOpen: false, lastChecksAt: stale, now: now))
    }

    func testPressureRiseTriggersARefresh() {
        XCTAssertTrue(AppState.pressureRose(from: .normal, to: .warn))
        XCTAssertTrue(AppState.pressureRose(from: .warn, to: .critical))
    }

    func testFallingOrSteadyPressureWaitsForTheNextPoll() {
        XCTAssertFalse(AppState.pressureRose(from: .critical, to: .warn))
        XCTAssertFalse(AppState.pressureRose(from: .warn, to: .warn))
    }

    func testNoReportYetIsNotARise() {
        XCTAssertFalse(AppState.pressureRose(from: nil, to: .critical))
    }

    func testNotificationTitlesNameTheKindOfAlert() {
        let critical = Finding(rule: "memory_pressure", severity: .critical, message: "", actions: [])
        let warning = Finding(rule: "memory_pressure", severity: .warn, message: "", actions: [])
        let growth = Finding(rule: "group_growth", severity: .warn, message: "", actions: [], group: "app:PhpStorm")
        XCTAssertEqual(AppState.notificationTitle(for: critical), "Memory pressure is critical")
        XCTAssertEqual(AppState.notificationTitle(for: warning), "Memory is getting tight")
        XCTAssertEqual(AppState.notificationTitle(for: growth), "Memory is growing fast")
    }
}
