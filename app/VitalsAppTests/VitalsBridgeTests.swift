import XCTest
@testable import VitalsApp

final class VitalsBridgeTests: XCTestCase {
    // A trimmed but real-shaped schema-4 response, matching what
    // `vitals_collect()` returns (see core/src/types.rs).
    private let successJSON = """
    {
        "schemaVersion": 4,
        "timestamp": "2026-12-12T18:00:00Z",
        "detailed": true,
        "memory": {
            "pressureLevel": "warn",
            "totalBytes": 25769803776,
            "usedBytes": 22978871296,
            "compressorBytes": 4294967296,
            "swapUsedBytes": 4080218931
        },
        "groups": [
            {
                "id": "containers", "kind": "containers", "name": "DDEV & containers",
                "detail": "OrbStack VM · 1 DDEV project running",
                "footprintBytes": 6120328397, "growthBytes": 3328599654, "processCount": 4,
                "action": { "action": "poweroff", "target": null, "label": "Power off" },
                "parts": [
                    { "name": "witte", "footprintBytes": 2254857830,
                      "action": { "action": "stop_project", "target": "witte", "label": "Stop" } }
                ]
            },
            {
                "id": "system", "kind": "system", "name": "macOS & services", "detail": null,
                "footprintBytes": 3221225472, "growthBytes": null, "processCount": 412,
                "action": null, "parts": []
            }
        ],
        "historySeconds": 600,
        "findings": [
            { "rule": "memory_pressure", "severity": "warn", "message": "Memory pressure is elevated.",
              "actions": ["poweroff"], "group": "containers" }
        ],
        "checks": [
            { "rule": "backup_paths_not_excluded", "severity": "info", "message": "Time Machine backs up ~/.orbstack",
              "actions": ["add_exclusions"], "group": null }
        ]
    }
    """

    private let errorJSON = """
    {"schemaVersion":4,"error":"`top` did not finish within 8s"}
    """

    func testDecodesASuccessfulReport() {
        let result = VitalsBridge.decode(successJSON)
        guard case .success(let report) = result else {
            return XCTFail("expected success, got \(result)")
        }
        XCTAssertEqual(report.schemaVersion, 4)
        XCTAssertEqual(report.memory.pressureLevel, .warn)
        XCTAssertEqual(report.groups.first?.kind, .containers)
        XCTAssertEqual(report.groups.first?.parts.first?.action?.target, "witte")
        XCTAssertNil(report.groups.last?.growthBytes)
        XCTAssertEqual(report.findings.first?.group, "containers")
        XCTAssertEqual(report.checks?.first?.rule, "backup_paths_not_excluded")
    }

    func testDecodesALightReportWithoutChecks() throws {
        var object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(successJSON.utf8)) as? [String: Any])
        object["detailed"] = false
        object["checks"] = NSNull()
        let light = String(decoding: try JSONSerialization.data(withJSONObject: object), as: UTF8.self)

        guard case .success(let report) = VitalsBridge.decode(light) else {
            return XCTFail("expected success")
        }
        XCTAssertFalse(report.detailed)
        XCTAssertNil(report.checks)
    }

    func testDecodesAReportedErrorEnvelope() {
        let result = VitalsBridge.decode(errorJSON)
        guard case .failure(let error) = result else {
            return XCTFail("expected failure, got \(result)")
        }
        XCTAssertEqual(error, .reported("`top` did not finish within 8s"))
    }

    func testRejectsGarbageAsMalformed() {
        let result = VitalsBridge.decode("not json at all")
        guard case .failure(let error) = result else {
            return XCTFail("expected failure, got \(result)")
        }
        XCTAssertEqual(error, .malformed)
    }

    func testDecodesAnIncident() {
        let json = """
        {"endedAt":"2026-12-07T15:42:00Z","pressureLevel":"critical","windowSeconds":600,
         "grew":[{"name":"DDEV & containers","footprintBytes":6442450944,"growthBytes":3221225472}]}
        """
        let incident = VitalsBridge.decodeIncident(json)
        XCTAssertEqual(incident?.pressureLevel, .critical)
        XCTAssertEqual(incident?.grew.first?.name, "DDEV & containers")
    }

    func testNullOrAnErrorMeansNoIncident() {
        XCTAssertNil(VitalsBridge.decodeIncident("null"))
        XCTAssertNil(VitalsBridge.decodeIncident(errorJSON))
    }
}
