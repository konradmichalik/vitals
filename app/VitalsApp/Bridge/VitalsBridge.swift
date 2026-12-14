import Foundation

enum VitalsCollectError: Error, Equatable {
    case nullPointer
    case invalidUTF8
    /// The `{"schemaVersion":...,"error":...}` shape the FFI returns when
    /// `vitals-core` itself failed (e.g. a probe error).
    case reported(String)
    case malformed
}

/// Calls into `vitals-ffi` and decodes its JSON responses. The `decode`
/// functions are kept separate from the FFI calls so the JSON handling is
/// testable without shelling out to system commands.
enum VitalsBridge {
    /// `detailed` adds `docker stats`, `ddev list` and `tmutil` — seconds
    /// of work, so only while the dropdown is open or checks are stale.
    static func collect(detailed: Bool) -> Result<VitalsReport, VitalsCollectError> {
        guard let ptr = vitals_collect(detailed) else {
            return .failure(.nullPointer)
        }
        defer { vitals_free_string(ptr) }
        return decode(String(cString: ptr))
    }

    /// One `sysctl`, cheap enough to call every couple of seconds.
    static func pressureLevel() -> PressureLevel? {
        switch vitals_pressure_level() {
        case 0: return .normal
        case 1: return .warn
        case 2: return .critical
        default: return nil
        }
    }

    /// Opens the app's session; returns the previous session's
    /// post-mortem if it ended without a clean exit.
    static func openSession() -> PostMortem? {
        guard let ptr = vitals_session_open() else { return nil }
        defer { vitals_free_string(ptr) }
        return decodeIncident(String(cString: ptr))
    }

    static func closeSession() {
        vitals_session_close()
    }

    static func lastIncident() -> PostMortem? {
        guard let ptr = vitals_last_incident() else { return nil }
        defer { vitals_free_string(ptr) }
        return decodeIncident(String(cString: ptr))
    }

    static func decode(_ json: String) -> Result<VitalsReport, VitalsCollectError> {
        guard let data = json.data(using: .utf8) else {
            return .failure(.invalidUTF8)
        }
        if let report = try? JSONDecoder().decode(VitalsReport.self, from: data) {
            return .success(report)
        }
        if let apiError = try? JSONDecoder().decode(VitalsAPIError.self, from: data) {
            return .failure(.reported(apiError.error))
        }
        return .failure(.malformed)
    }

    /// `null` (no incident) and an error envelope both mean "nothing to
    /// show" here: a missing post-mortem must never block the app.
    static func decodeIncident(_ json: String) -> PostMortem? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(PostMortem.self, from: data)
    }
}
