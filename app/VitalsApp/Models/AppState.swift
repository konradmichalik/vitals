import SwiftUI

/// Polls `vitals-ffi` and republishes the result for SwiftUI.
///
/// Two loops:
/// - every 2 s, the macOS pressure level alone (one `sysctl`). A rise
///   triggers a full refresh right away instead of waiting for the next
///   poll — a memory freeze can build up faster than 10 s.
/// - every 10 s, a report. Light in the background (memory, processes,
///   footprints); detailed (`docker stats`, `ddev list`, `tmutil`) only
///   while the dropdown is open or the silent checks are older than
///   five minutes.
///
/// The decisions are pure static functions so they're testable without
/// a timer or the FFI.
@MainActor
final class AppState: ObservableObject {
    @Published private(set) var report: VitalsReport?
    @Published private(set) var lastError: VitalsCollectError?
    @Published private(set) var lastUpdated: Date?
    /// Silent checks from the last detailed report — light reports carry
    /// none, so they're kept here between detailed ones.
    @Published private(set) var checks: [Finding] = []
    @Published private(set) var trends: [String: [Double]] = [:]
    /// The most recent unclean shutdown, if one was ever recorded.
    @Published private(set) var incident: PostMortem?

    @AppStorage(AppNotifier.alertStorageKey) private var notifyOnAlerts = true
    private var lastAlertSeverities: [String: Severity] = [:]
    private var lastNotifiedAt: [String: Date] = [:]
    private var lastChecksAt: Date?
    private var popoverOpen = false
    private var refreshing = false
    private var pendingRefresh = false
    private var pollTask: Task<Void, Never>?
    private var pressureTask: Task<Void, Never>?

    nonisolated static let pollInterval: TimeInterval = 10
    nonisolated static let pressureInterval: TimeInterval = 2
    nonisolated static let checksMaxAge: TimeInterval = 5 * 60
    /// How long an alert must stay quiet before it may notify again, so
    /// one hovering at its threshold doesn't notify on every crossing.
    nonisolated static let notificationCooldown: TimeInterval = 15 * 60

    /// Starts the session and both loops. Called by `AppDelegate` once
    /// launched — never from `init`, so the test host never opens a
    /// session it would then leave looking like a crash.
    func start() {
        if let previous = VitalsBridge.openSession() {
            incident = previous
            notifyAboutIncident(previous)
        } else {
            incident = VitalsBridge.lastIncident()
        }
        pollTask = Task { [weak self] in await self?.pollLoop() }
        pressureTask = Task { [weak self] in await self?.pressureLoop() }
    }

    /// Marks the session as ended on purpose, so the next launch doesn't
    /// report this quit as an incident.
    func stop() {
        pollTask?.cancel()
        pressureTask?.cancel()
        VitalsBridge.closeSession()
    }

    func setPopoverOpen(_ open: Bool) {
        popoverOpen = open
        if open {
            Task { await refresh() }
        }
    }

    /// A request that arrives mid-refresh (the dropdown opening during a
    /// background poll) runs once the current one finishes instead of
    /// being dropped — otherwise the dropdown would sit on a light report
    /// without container parts until the next poll.
    func refresh() async {
        guard !refreshing else {
            pendingRefresh = true
            return
        }
        refreshing = true
        repeat {
            pendingRefresh = false
            await collectOnce()
        } while pendingRefresh
        refreshing = false
    }

    private func collectOnce() async {
        let detailed = Self.wantsDetail(popoverOpen: popoverOpen, lastChecksAt: lastChecksAt, now: Date())
        let result = await Task.detached(priority: .utility) {
            VitalsBridge.collect(detailed: detailed)
        }.value

        switch result {
        case .success(let report):
            self.report = report
            lastError = nil
            trends = GroupTrend.appending(report.groups, to: trends)
            if let checks = report.checks {
                self.checks = checks
                lastChecksAt = Date()
            }
            notifyAboutNewAlerts(in: report)
        case .failure(let error):
            lastError = error
        }
        lastUpdated = Date()
    }

    nonisolated static func wantsDetail(popoverOpen: Bool, lastChecksAt: Date?, now: Date) -> Bool {
        guard !popoverOpen else { return true }
        guard let lastChecksAt else { return true }
        return now.timeIntervalSince(lastChecksAt) >= checksMaxAge
    }

    /// Only a rise is urgent: a falling level is picked up by the next
    /// regular poll.
    nonisolated static func pressureRose(from previous: PressureLevel?, to current: PressureLevel) -> Bool {
        guard let previous else { return false }
        return current > previous
    }

    /// `lastAlertSeverities` is updated even with notifications off —
    /// otherwise turning them on later would treat every alert that's
    /// already firing as new.
    private func notifyAboutNewAlerts(in report: VitalsReport) {
        let current = FindingAlertTransition.alertingSeverities(in: report.findings)
        let newlyAlerting = FindingAlertTransition.newlyAlerting(previous: lastAlertSeverities, current: current)
        lastAlertSeverities = current

        guard notifyOnAlerts else { return }
        let now = Date()
        for id in newlyAlerting {
            guard let finding = report.findings.first(where: { $0.id == id }) else { continue }
            guard FindingAlertTransition.shouldNotify(
                rule: id, now: now, lastNotifiedAt: lastNotifiedAt, cooldown: Self.notificationCooldown
            ) else { continue }
            lastNotifiedAt[id] = now

            let isCritical = finding.severity == .critical
            AppNotifier.notify(
                id: id,
                title: Self.notificationTitle(for: finding),
                body: finding.message,
                kind: isCritical ? .critical : .warning
            )
        }
    }

    nonisolated static func notificationTitle(for finding: Finding) -> String {
        switch (finding.rule, finding.severity) {
        case ("memory_pressure", .critical): return "Memory pressure is critical"
        case ("memory_pressure", _): return "Memory is getting tight"
        default: return "Memory is growing fast"
        }
    }

    private func notifyAboutIncident(_ incident: PostMortem) {
        guard notifyOnAlerts else { return }
        let body = incident.grew.first.map {
            "\($0.name) grew by \(ByteFormat.gb(UInt64(max(0, $0.growthBytes)))) in the minutes before. Open Vitals for details."
        } ?? "Open Vitals to see what was running."
        AppNotifier.notify(id: "incident", title: "Your Mac stopped unexpectedly", body: body, kind: .warning)
    }

    private func pollLoop() async {
        while !Task.isCancelled {
            await refresh()
            try? await Task.sleep(nanoseconds: UInt64(Self.pollInterval * 1_000_000_000))
        }
    }

    private func pressureLoop() async {
        while !Task.isCancelled {
            try? await Task.sleep(nanoseconds: UInt64(Self.pressureInterval * 1_000_000_000))
            let level = await Task.detached(priority: .utility) { VitalsBridge.pressureLevel() }.value
            if let level, Self.pressureRose(from: report?.memory.pressureLevel, to: level) {
                await refresh()
            }
        }
    }
}
