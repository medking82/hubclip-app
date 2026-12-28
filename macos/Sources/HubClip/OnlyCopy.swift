import AppKit
import HubClipCore

/// Keeps a second HubClip from running beside the first.
@MainActor
enum OnlyCopy {
    private static let id = Bundle.main.bundleIdentifier ?? "com.medking82.hubclip"
    private static let show = Notification.Name(id + ".show")

    /// False if another copy runs; it has then been asked to show itself.
    static func claim() -> Bool {
        if claimed() {
            endOlder()
            return true
        }
        DistributedNotificationCenter.default().postNotificationName(show, object: nil, userInfo: nil, deliverImmediately: true)
        // It may be about to end, as when HubClip is quit and opened again.
        return wait(2) { claimed() }
    }

    static func whenAsked(_ target: Any, _ action: Selector) {
        DistributedNotificationCenter.default().addObserver(
            target, selector: action, name: show, object: nil, suspensionBehavior: .deliverImmediately)
    }

    /// If the claim cannot be made at all, running is better than not.
    private static func claimed() -> Bool {
        do { return try claimComputer() } catch {
            NSLog("claim: \(error.localizedDescription)")
            return true
        }
    }

    /// Versions up to 0.2.0 make no claim, so one may still be running.
    private static func endOlder() {
        let others = NSRunningApplication.runningApplications(withBundleIdentifier: id)
            .filter { $0.processIdentifier > 0 && $0.processIdentifier != getpid() }
        guard !others.isEmpty else { return }
        others.forEach { $0.terminate() }
        let gone = { others.allSatisfy { kill($0.processIdentifier, 0) != 0 } }
        if !wait(4, for: gone) {
            others.forEach { $0.forceTerminate() }
            _ = wait(1, for: gone)
        }
    }

    private static func wait(_ seconds: Double, for done: () -> Bool) -> Bool {
        let end = Date(timeIntervalSinceNow: seconds)
        while !done() {
            if Date() > end { return false }
            usleep(50_000)
        }
        return true
    }
}
