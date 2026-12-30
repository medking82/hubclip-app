import Foundation
import HubClipCore
import Observation

/// What the interface shows. The Rust core does the work and reports here.
@MainActor @Observable
final class HubModel {
    enum Television: Equatable {
        case connecting
        case connected
        case unreachable(String)
    }

    private(set) var side: Side?
    private(set) var television = Television.connecting
    /// The last button press: how long the TV took, or why it failed.
    private(set) var lastSwitch: Result<UInt64, Failure>?
    /// Set when the app cannot run at all, such as a faulty settings file.
    private(set) var problem: String?
    private(set) var busy = false
    /// False if no TV is set up.
    private(set) var follows = true
    private(set) var name = "LG TV"
    /// Every screen that is set up, also those switched off.
    private(set) var screens: [Screen] = []
    var anyFollows: Bool { follows || screens.contains(where: \.enabled) }
    @ObservationIgnored private var core: Core?

    struct Failure: Error { let reason: String }

    /// With made-up screens it only draws.
    convenience init(screens: [Screen]) {
        self.init()
        self.screens = screens
        television = .connected
    }

    func start(core: Result<Core, Error>) {
        switch core {
        case let .success(core):
            self.core = core
            screens = core.screens()
            core.start(listener: Relay { [weak self] in self?.apply($0) })
        case let .failure(error):
            problem = describe(error)
        }
    }

    func showOnTelevision() {
        perform(showOnTv)
    }

    func pairTelevision() {
        perform(pair)
    }

    func follow(_ screen: ScreenId, _ on: Bool) {
        guard let core else { return }
        perform { try core.enableScreen(id: screen, on: on) }
    }

    func remove(_ screen: ScreenId) {
        guard let core else { return }
        perform { try core.removeScreen(id: screen) }
    }

    private func perform(_ work: @escaping @Sendable () throws -> Void) {
        busy = true
        Task {
            // The core blocks while it waits, so keep it off Swift's own threads.
            let error = await withCheckedContinuation { done in
                DispatchQueue.global().async {
                    do { try work(); done.resume(returning: String?.none) } catch { done.resume(returning: describe(error)) }
                }
            }
            problem = error
            // Nothing is reported when a screen that is off goes away.
            if let core { screens = core.screens() }
            busy = false
        }
    }

    private func apply(_ update: Update) {
        switch update {
        case let .side(side): self.side = side
        case let .starting(follows, name):
            self.follows = follows
            self.name = name ?? "LG TV"
            television = .connecting
            if let core { screens = core.screens() }
            if !anyFollows { side = nil }
        case .tvConnected: television = .connected
        case let .tvUnreachable(reason): television = .unreachable(reason)
        case let .followed(switched, milliseconds):
            television = .connected
            if switched { lastSwitch = .success(milliseconds) }
        case let .followFailed(reason): lastSwitch = .failure(Failure(reason: reason))
        }
    }
}

func describe(_ error: Error) -> String {
    if case let HubClipError.Failed(reason) = error { reason } else { error.localizedDescription }
}

/// Carries updates from the core's threads to the main one, in order.
private final class Relay: Listener {
    private let deliver: @MainActor @Sendable (Update) -> Void

    init(_ deliver: @escaping @MainActor @Sendable (Update) -> Void) {
        self.deliver = deliver
    }

    func updated(update: Update) {
        DispatchQueue.main.async { [deliver] in
            MainActor.assumeIsolated { deliver(update) }
        }
    }
}
