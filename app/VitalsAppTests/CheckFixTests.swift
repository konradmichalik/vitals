import XCTest
@testable import VitalsApp

final class CheckFixTests: XCTestCase {
    func testOffersTheFirstRunnableAction() {
        let check = Finding(rule: "backup_scanning_container_data", severity: .info, message: "", actions: ["stop_backup", "add_exclusions"])
        XCTAssertEqual(CheckFix.action(for: check), GroupAction(action: "stop_backup", target: nil, label: "Stop backup"))
    }

    /// `stop_project` needs a project name the check doesn't carry; the
    /// row links to the group instead of running it blind.
    func testOffersNothingForAnActionThatNeedsATarget() {
        let check = Finding(rule: "ddev_project_problems", severity: .info, message: "", actions: ["stop_project"], group: "containers")
        XCTAssertNil(CheckFix.action(for: check))
    }
}
