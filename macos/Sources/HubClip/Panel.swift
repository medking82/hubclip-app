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
        state.shown ? window.makeKeyAndOrderFront(nil) : open(below: icon)
    }

    /// Shows the panel for a moment while its look is being changed. The
    /// keyboard stays with the settings.
    func preview(below icon: NSRect?) {
        if !state.shown { open(below: icon, takesKeyboard: false) } else if window.isKeyWindow { return }
        preview?.cancel()
        preview = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            // Whoever clicked into it is using it.
            guard !Task.isCancelled, let self, !window.isKeyWindow else { return }
            close(animated: true)
        }
    }

    private func open(below icon: NSRect?, takesKeyboard: Bool = true) {
        window.layoutIfNeeded()
        let size = window.contentView?.fittingSize ?? .zero
        let screen = NSScreen.screens.first { $0.frame.contains(icon?.origin ?? NSEvent.mouseLocation) } ?? NSScreen.main
        let area = screen?.visibleFrame ?? .zero
        let middle = icon?.midX ?? area.midX
        // The panel stays on screen; only its empty margin may hang over.
        let x = min(max(middle - size.width / 2, area.minX - Self.margin + 8), area.maxX - size.width + Self.margin - 8)
        window.setFrame(NSRect(x: x, y: area.maxY - size.height + Self.margin - 6, width: size.width, height: size.height), display: true)
        state.reset()
        if takesKeyboard { window.makeKeyAndOrderFront(nil) } else { window.orderFrontRegardless() }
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
