import Foundation
import HubClipCore
import Observation
import SystemConfiguration

@MainActor @Observable
final class SetupModel {
    private(set) var view: SetupView
    private(set) var failed = false
    private(set) var needed: Bool?
    var locked: Bool { joining || view.joining || closing }

    private let ask: @Sendable (SetupAsk) throws -> SetupView
    private let work = DispatchQueue(label: "setup", qos: .userInitiated)
    private var joining = false
    private var closing = false
    @ObservationIgnored private(set) var isOpen = false
    @ObservationIgnored private var inFlight = false
    @ObservationIgnored private var acting = false
    @ObservationIgnored private var queued: SetupAsk?
    @ObservationIgnored private var timer: Task<Void, Never>?

    init(view: SetupView = .welcome, needed: @escaping @Sendable () -> Bool = { false },
         ask: @escaping @Sendable (SetupAsk) throws -> SetupView) {
        self.view = view
        self.ask = ask
        work.async { [weak self] in
            let answer = needed()
            DispatchQueue.main.async { [weak self] in self?.needed = answer }
        }
    }

    convenience init(core: Core, clips: Clips) throws {
        let host = SCDynamicStoreCopyLocalHostName(nil) as String?
        let setup = try Setup(core: core, clips: clips, name: thisMac, host: host)
        self.init(needed: { setup.needed() }, ask: { setup.ask(ask: $0) })
    }

    func open(_ item: SetupItem? = nil) { send(.open(item)) }
    func close() { send(.close) }

    func send(_ action: SetupAsk) {
        switch action {
        case .open where !isOpen:
            guard !closing else { return }
            isOpen = true
        case .close:
            guard isOpen else { return }
            isOpen = false
            closing = true
        case .look:
            guard isOpen, !inFlight else { return }
        default:
            guard isOpen, !acting, !locked else { return }
        }
        timer?.cancel()
        timer = nil
        acting = action != .look
        if case .join = action { joining = true }
        if inFlight {
            // Closing takes precedence over an action waiting behind a look.
            queued = action
        } else {
            request(action)
        }
    }

    private func request(_ action: SetupAsk) {
        inFlight = true
        let clock = ContinuousClock()
        let polled = action == .look ? clock.now : nil
        work.async { [self, ask] in
            let answer = try? ask(action)
            // Keep the model alive until a queued close reaches the core.
            DispatchQueue.main.async {
                self.inFlight = false
                if let next = self.queued {
                    self.queued = nil
                    self.request(next)
                    return
                }
                self.acting = false
                self.joining = false
                self.failed = answer == nil
                if action == .close {
                    self.view = answer ?? .welcome
                    self.closing = false
                } else if let answer, answer != self.view {
                    self.view = answer
                }
                self.poll(since: polled ?? clock.now)
            }
        }
    }

    private func poll(since start: ContinuousClock.Instant) {
        guard isOpen else { return }
        let deadline = start.advanced(by: view.pollInterval)
        timer = Task { [weak self] in
            do { try await Task.sleep(until: deadline, clock: .continuous) } catch { return }
            guard !Task.isCancelled else { return }
            self?.send(.look)
        }
    }
}

extension SetupView {
    static var welcome: Self {
        Self(step: .welcome, joined: false, tvs: [], tv: nil, input: nil, secondsLeft: 0,
             presses: 0, settling: false, side: nil, digits: nil, joining: false, peer: nil,
             done: SetupDone(tv: false, input: false, hub: false, peer: false), replug: false, trouble: nil,
             monitors: [], monitor: nil, monitorInput: nil, monitorInputs: [], monitorBusy: false, screens: [])
    }

    fileprivate var pollInterval: Duration {
        if joining || monitorBusy { return .milliseconds(200) }
        switch step {
        case .tvSearch, .tvAllow, .hdmiTry, .learn, .code: return .milliseconds(200)
        default: return .seconds(1)
        }
    }
}
