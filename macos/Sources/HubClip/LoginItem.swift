import Foundation
import ServiceManagement

/// Opening at login. A copy installed by packaging/install.sh has a login
/// service, which also restarts it after a crash; any other is a login item.
/// Only one of the two is ever on, or HubClip would be started twice.
@MainActor
enum LoginItem {
    private static let service = URL(filePath: NSHomeDirectory())
        .appending(path: "Library/LaunchAgents/\(Bundle.main.bundleIdentifier ?? "com.medking82.hubclip").plist")

    static var enabled: Bool {
        get {
            guard let job else { return SMAppService.mainApp.status == .enabled }
            return starts(job) && !refused
        }
        set {
            do {
                if var job {
                    // launchd reads this at the next login. The running copy
                    // stays as it is, and so does its restart after a crash.
                    job["RunAtLoad"] = newValue
                    job["KeepAlive"] = newValue ? ["SuccessfulExit": false] : nil
                    try PropertyListSerialization.data(fromPropertyList: job, format: .xml, options: 0).write(to: service, options: .atomic)
                } else if newValue {
                    try SMAppService.mainApp.register()
                } else {
                    try SMAppService.mainApp.unregister()
                }
            } catch {
                NSLog("login item: \(error.localizedDescription)")
            }
            // Switched off in System Settings, which only the user can undo.
            if newValue, refused { SMAppService.openSystemSettingsLoginItems() }
        }
    }

    /// The installer may have added its service to a copy that already was a
    /// login item.
    static func settle() {
        guard let job, SMAppService.mainApp.status == .enabled else { return }
        if !starts(job) { enabled = true }
        do { try SMAppService.mainApp.unregister() } catch { NSLog("login item: \(error.localizedDescription)") }
    }

    private static var refused: Bool {
        (job == nil ? SMAppService.mainApp.status : SMAppService.statusForLegacyPlist(at: service)) == .requiresApproval
    }

    /// The service, unless the program it starts is gone.
    private static var job: [String: Any]? {
        guard let data = try? Data(contentsOf: service),
              let job = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
              let program = (job["ProgramArguments"] as? [String])?.first,
              FileManager.default.isExecutableFile(atPath: program) else { return nil }
        return job
    }

    private static func starts(_ job: [String: Any]) -> Bool {
        job["RunAtLoad"] as? Bool == true || job["KeepAlive"] != nil
    }
}
