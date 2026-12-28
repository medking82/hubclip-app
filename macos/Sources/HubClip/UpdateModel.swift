import AppKit
import HubClipCore
import Observation

/// The updater, as the settings show it.
@MainActor @Observable
final class UpdateModel {
    private(set) var status = UpdateStatus.unknown
    /// False for a copy built from source.
    private(set) var supported = false
    @ObservationIgnored private var updates: Updates?

    let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""

    #if DEBUG
        static var sample: UpdateModel {
            let model = UpdateModel()
            model.supported = true
            model.status = .newest
            return model
        }
    #endif

    /// `quiet` says whether a restart would go unnoticed.
    func start(quiet: @escaping @MainActor @Sendable () -> Bool) {
        updates = startUpdates(host: UpdateRelay(quiet: quiet) { [weak self] in self?.status = $0 })
        supported = updates != nil
    }

    func look() {
        updates?.look()
    }

    var words: String {
        switch status {
        case .unknown: version
        case .looking: String(localized: "\(version), looking for a new one")
        case .newest: String(localized: "\(version), the newest")
        case let .waiting(new): String(localized: "\(new) is ready and waits until you are done")
        case let .installing(new): String(localized: "Installing \(new)")
        case let .failed(reason): reason
        }
    }
}

private final class UpdateRelay: UpdateHost {
    private let mayRestart: @MainActor @Sendable () -> Bool
    private let deliver: @MainActor @Sendable (UpdateStatus) -> Void

    init(quiet: @escaping @MainActor @Sendable () -> Bool, deliver: @escaping @MainActor @Sendable (UpdateStatus) -> Void) {
        mayRestart = quiet
        self.deliver = deliver
    }

    func automatic() -> Bool {
        UserDefaults.standard.bool(forKey: Preferences.updates)
    }

    func quiet() -> Bool {
        DispatchQueue.main.sync { MainActor.assumeIsolated { mayRestart() } }
    }

    func changed(status: UpdateStatus) {
        DispatchQueue.main.async { [deliver] in
            MainActor.assumeIsolated { deliver(status) }
        }
    }
}
