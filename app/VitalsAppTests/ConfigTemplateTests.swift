import XCTest
@testable import VitalsApp

final class ConfigTemplateTests: XCTestCase {
    func testTemplateIsValidTomlCommentaryPlusSections() {
        let contents = ConfigTemplate.contents
        XCTAssertTrue(contents.contains("[rules]"))
        XCTAssertTrue(contents.contains("[thresholds]"))
        XCTAssertTrue(contents.contains("[actions]"))
    }

    /// Every knob the core reads should be visible (commented out)
    /// rather than something you only learn about from the source.
    func testTemplateDocumentsEveryKey() {
        let keys = ["growth_warn_gb", "ignore", "timemachine_exclusions", "retired_versions", "require_confirmation"]
        for key in keys {
            XCTAssertTrue(ConfigTemplate.contents.contains(key), "template is missing \(key)")
        }
    }

    /// The removed thresholds would be silently ignored by the core, so
    /// the template must not suggest they still do something.
    func testTemplateNoLongerMentionsRemovedThresholds() {
        for key in ["load_warn_factor", "runaway_cpu_percent", "orbstack_cpu_percent", "docker_reclaimable_warn_gb"] {
            XCTAssertFalse(ConfigTemplate.contents.contains(key), "template still mentions \(key)")
        }
    }

    /// Everything ships commented out, so writing the template over a
    /// fresh install can never change behaviour on its own.
    func testTemplateLeavesEverySettingCommentedOut() {
        let assignments = ConfigTemplate.contents
            .split(separator: "\n")
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { $0.contains("=") && !$0.hasPrefix("#") }
        XCTAssertTrue(assignments.isEmpty, "uncommented settings: \(assignments)")
    }
}
