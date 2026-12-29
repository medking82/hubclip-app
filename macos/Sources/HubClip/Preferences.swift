import Foundation

enum Preferences {
    /// 0 is solid, 1 has no tint at all. The settings show the opposite, opacity.
    static let transparency = "transparency"
    static let limit = "clipboardLimit"
    static let skipsPrivate = "skipsPrivateContent"
    static let clearsAtLogin = "clearsAtLogin"
    static let updates = "updatesAutomatically"

    static func registerDefaults() {
        UserDefaults.standard.register(defaults: [transparency: 0.3, limit: 200, skipsPrivate: true, clearsAtLogin: true, updates: true])
    }
}

let thisMac = Host.current().localizedName ?? "Mac"
