import ServiceManagement

/// Opening at login. A copy installed by packaging/install.sh has its own
/// login service, which also restarts it after a crash.
@MainActor
enum LoginItem {
    static let hasService = FileManager.default.fileExists(
        atPath: NSHomeDirectory() + "/Library/LaunchAgents/com.medking82.hubclip.plist")

    static var enabled: Bool {
        get { SMAppService.mainApp.status == .enabled }
        set {
            do {
                if newValue { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            } catch {
                NSLog("login item: \(error.localizedDescription)")
            }
        }
    }
}
