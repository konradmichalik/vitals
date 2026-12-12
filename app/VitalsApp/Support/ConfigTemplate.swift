import Foundation

/// Rather than mirroring each value of `~/.vitals.toml` as a native
/// control — which would mean writing TOML back out from Swift and
/// clobbering hand-written comments — Settings writes this fully
/// commented template once and opens it.
enum ConfigTemplate {
    static let path = FileManager.default
        .homeDirectoryForCurrentUser
        .appendingPathComponent(".vitals.toml")

    static let contents = """
        # Vitals configuration — every setting below is optional and shown
        # with its default. Uncomment a line to override it.

        [thresholds]
        # How much one group (an app, an agent session, the container VM)
        # may grow within 10 minutes before that alone raises an alert.
        # Memory pressure needs no threshold: macOS reports it.
        # growth_warn_gb = 2.0

        [rules]
        # Rule names to silence, alerts and checks alike. Alerts:
        # "memory_pressure", "group_growth". Checks: the "rule" field of
        # an entry under "checks" in `vitals --json`.
        # ignore = []

        [watch]
        # Paths that should be excluded from Time Machine backups.
        # timemachine_exclusions = ["~/.orbstack", "~/.ddev"]

        [ide]
        # IDE versions whose agents still running count as orphaned.
        # retired_versions = []

        [actions]
        # The menu bar app always confirms before running an action; this
        # only affects `vitals --fix` on the command line.
        # require_confirmation = true

        """

    /// Returns the file's URL, writing the template first if nothing is
    /// there yet. An existing config is never touched.
    static func ensureExists() throws -> URL {
        guard !FileManager.default.fileExists(atPath: path.path) else { return path }
        try contents.write(to: path, atomically: true, encoding: .utf8)
        return path
    }
}
