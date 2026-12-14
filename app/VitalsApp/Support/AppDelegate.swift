import AppKit
import Combine
import SwiftUI
import UserNotifications

/// Owns the `NSStatusItem` directly via AppKit rather than SwiftUI's
/// `MenuBarExtra`, so the popover's open/close can drive how detailed
/// the polling is, and the icon can be tinted without losing its
/// template rendering. The icon stays a template image (colored by the
/// OS like every other menu bar icon) and only takes a tint while an
/// alert is firing: amber for a warning, red for critical.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    @AppStorage(AppNotifier.alertStorageKey) private var notifyOnAlerts = true

    let appState = AppState()

    private var statusItem: NSStatusItem?
    private var popover: NSPopover?
    private var cancellable: AnyCancellable?
    private var popoverObserver: NSObjectProtocol?

    /// `xcodebuild test` hosts the app in a process that UNUserNotificationCenter
    /// can't resolve a bundle identity for (it crashes with "could not
    /// determine bundleIdentifier") — confirmed real, `open`-launched
    /// Debug and Release builds both work fine, so this is a test-runner
    /// artifact, not a product bug. Skipping notification setup under
    /// test avoids the crash without touching real launch behavior.
    private var isRunningTests: Bool {
        ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
    }

    /// `LSUIElement` in Info.plist would keep the app out of the Dock
    /// from the very first instant, but Notification Center's icon
    /// lookup for a sender never resolves for apps that never once
    /// registered as Dock-eligible — banners rendered a blank placeholder
    /// where the app icon belongs, even though the icon itself is set up
    /// correctly (Finder, Launch Services, `CFBundleIconName` all resolve
    /// it fine). Switching the activation policy here instead, as early
    /// as possible, gives Launch Services that one legitimate pass while
    /// still hiding the Dock icon before the app is visibly usable.
    func applicationWillFinishLaunching(_ notification: Foundation.Notification) {
        guard !isRunningTests else { return }
        NSApp.setActivationPolicy(.accessory)
    }

    func applicationDidFinishLaunching(_ notification: Foundation.Notification) {
        guard !isRunningTests else { return }
        UNUserNotificationCenter.current().delegate = self
        if notifyOnAlerts {
            AppNotifier.requestPermission()
        }
        setupStatusItem()
        appState.start()
    }

    func applicationWillTerminate(_ notification: Foundation.Notification) {
        guard !isRunningTests else { return }
        appState.stop()
    }

    private func setupStatusItem() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = item.button {
            let icon = NSImage(systemSymbolName: "waveform.path.ecg", accessibilityDescription: "Vitals")
            icon?.isTemplate = true
            button.image = icon
            button.action = #selector(toggleDropdown)
            button.target = self
        }
        statusItem = item

        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = NSHostingController(rootView: MenubarView().environmentObject(appState))
        self.popover = popover

        // `.transient` closes the popover on an outside click without
        // going through `toggleDropdown`, so closing is observed here.
        popoverObserver = NotificationCenter.default.addObserver(
            forName: NSPopover.didCloseNotification, object: popover, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in self?.appState.setPopoverOpen(false) }
        }

        cancellable = appState.$report.sink { [weak self] report in
            self?.updateIcon(for: report?.findings ?? [])
        }
    }

    /// Neutral while nothing needs attention: the icon only speaks up
    /// when an alert fires.
    private func updateIcon(for findings: [Finding]) {
        let light = TrafficLight.from(findings: findings)
        statusItem?.button?.contentTintColor = light == .green ? nil : NSColor(light.color)
        statusItem?.button?.toolTip = TrafficLight.tooltip(for: findings)
    }

    @objc private func toggleDropdown() {
        guard let popover, let button = statusItem?.button else { return }
        if popover.isShown {
            popover.performClose(nil)
        } else {
            // `.transient` dismisses on an outside click via NSPopover's
            // own event monitor, set up as part of showing the popover
            // and taking key window status — manually forcing
            // `.becomeKey()` on its window right after `.show()` (the
            // previous code here) stepped on that internal setup, so
            // outside clicks never dismissed it. Activating the app
            // first is the standard way an accessory app's popover gets
            // real focus without needing to manage window key status by
            // hand.
            NSApp.activate(ignoringOtherApps: true)
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            appState.setPopoverOpen(true)
        }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .sound])
    }
}
