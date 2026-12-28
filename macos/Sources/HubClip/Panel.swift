import AppKit
import Carbon.HIToolbox
import HubClipCore
import SwiftUI

/// Shows the panel without making HubClip the active app.
@MainActor
final class PanelController {
    /// Room around the panel for its spring to overshoot.
    static let margin: CGFloat = 24

    private let window: Window
    private let state = PanelState()
    private var outside: Any?
    private var preview: Task<Void, Never>?

    private final class Window: NSPanel {
        var press: (PanelState.Key) -> Void = { _ in }

        override var canBecomeKey: Bool { true }

        /// Before the search field, which would use the arrow keys itself.
        override func sendEvent(_ event: NSEvent) {
            // While typing Chinese, these keys belong to the input method.
            let composing = (firstResponder as? NSTextView)?.hasMarkedText() ?? false
            if event.type == .keyDown, !composing, let key = PanelState.Key(event) { return press(key) }
            super.sendEvent(event)
        }
    }

    init(hub: HubModel, clips: ClipModel, settings: @escaping () -> Void) {
        window = Window(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        window.level = .popUpMenu
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        window.isMovableByWindowBackground = true
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        window.isReleasedWhenClosed = false
        state.close = { [weak self] in self?.close(animated: $0) }
        state.settings = { [weak self] in
            self?.close(animated: true)
            settings()
        }
        window.press = { [weak self] in self?.state.press($0) }
        let view = NSHostingView(rootView: PanelView(hub: hub, clips: clips, state: state).padding(Self.margin))
        view.sizingOptions = .intrinsicContentSize
        window.contentView = view
    }

    var isOpen: Bool { state.shown }

    func toggle(below icon: NSRect?) {
        preview?.cancel()
        state.shown ? close(animated: true) : open(below: icon)
    }

    func show(below icon: NSRect?) {
        preview?.cancel()
        guard state.shown else { return open(below: icon) }
        window.level = .popUpMenu
        window.makeKeyAndOrderFront(nil)
    }

    /// Shows the panel for a moment while its look is being changed: next to the
    /// settings and behind them, so it never covers what is being dragged. The
    /// keyboard stays with the settings.
    func preview(beside settings: NSWindow) {
        if state.shown, window.isKeyWindow { return }
        let area = (settings.screen ?? NSScreen.main)?.visibleFrame ?? .zero
        let size = Fit.panel(in: area.size)
        window.level = settings.level
        place(Fit.beside(settings.frame, size, in: area))
        window.order(.below, relativeTo: settings.windowNumber)
        if !state.shown { appear() }
        preview?.cancel()
        preview = Task { [weak self] in
            repeat { try? await Task.sleep(for: .seconds(2)) } while !Task.isCancelled && NSEvent.pressedMouseButtons != 0
            // Whoever clicked into it is using it.
            guard !Task.isCancelled, let self, !window.isKeyWindow else { return }
            close(animated: true)
        }
    }

    private func open(below icon: NSRect?) {
        let screen = NSScreen.screens.first { $0.frame.contains(icon?.origin ?? NSEvent.mouseLocation) } ?? NSScreen.main
        let area = screen?.visibleFrame ?? .zero
        let size = Fit.panel(in: area.size)
        let middle = icon?.midX ?? area.midX
        let x = min(max(middle - size.width / 2, area.minX + 8), area.maxX - size.width - 8)
        window.level = .popUpMenu
        place(NSRect(x: x, y: area.maxY - size.height - 6, width: size.width, height: size.height))
        window.makeKeyAndOrderFront(nil)
        appear()
    }

    /// The window is larger than the panel by an empty margin, which may hang
    /// over the edge of the screen.
    private func place(_ panel: NSRect) {
        state.size = panel.size
        window.setFrame(panel.insetBy(dx: -Self.margin, dy: -Self.margin), display: true)
    }

    private func appear() {
        state.reset()
        state.shown = true
        outside = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            MainActor.assumeIsolated { self?.close(animated: true) }
        }
    }

    /// Pasting closes at once, so the other app has the keyboard back.
    private func close(animated: Bool) {
        guard state.shown else { return }
        state.shown = false
        if let outside { NSEvent.removeMonitor(outside) }
        outside = nil
        guard animated, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return window.orderOut(nil) }
        let session = state.session
        Task {
            try? await Task.sleep(for: .milliseconds(180))
            // Opened again meanwhile: leave it, the spring has already turned round.
            if !state.shown, state.session == session { window.orderOut(nil) }
        }
    }
}

@MainActor @Observable
final class PanelState {
    var shown = false
    var size = Fit.panel(in: CGSize(width: 1920, height: 986))
    var query = ""
    var filter = Filter.all
    /// Where the pointer or the arrow keys are.
    var focus: String?
    /// In the order they were chosen.
    var picked: [String] = []
    /// Counts openings.
    private(set) var session = 0
    @ObservationIgnored var close: (_ animated: Bool) -> Void = { _ in }
    @ObservationIgnored var settings: () -> Void = {}
    @ObservationIgnored var press: (Key) -> Void = { _ in }

    enum Key {
        case up, down, enter, escape
        /// With Command: pastes that entry.
        case number(Int)

        init?(_ event: NSEvent) {
            if event.modifierFlags.contains(.command) {
                if event.isCommandW { self = .escape; return }
                guard let n = Int(event.charactersIgnoringModifiers ?? ""), n > 0 else { return nil }
                self = .number(n)
                return
            }
            switch Int(event.keyCode) {
            case kVK_UpArrow: self = .up
            case kVK_DownArrow: self = .down
            case kVK_Return, kVK_ANSI_KeypadEnter: self = .enter
            case kVK_Escape: self = .escape
            default: return nil
            }
        }
    }

    enum Filter: CaseIterable {
        case all, text, images, links

        func allows(_ clip: Clip) -> Bool {
            switch self {
            case .all: true
            case .text: clip.kind == .text
            case .images: clip.kind == .image
            case .links: clip.kind == .link
            }
        }

        var name: LocalizedStringKey {
            switch self {
            case .all: "All"
            case .text: "Text"
            case .images: "Images"
            case .links: "Links"
            }
        }
    }

    func reset() {
        session += 1
        (query, filter, focus, picked) = ("", .all, nil, [])
    }

    func toggle(_ id: String) {
        if let i = picked.firstIndex(of: id) { picked.remove(at: i) } else { picked.append(id) }
    }
}
