import AppKit
import HubClipCore
import SwiftUI

@MainActor
final class SetupWindow: NSObject, NSWindowDelegate {
    private let model: SetupModel
    private var window: Window?
    var isOpen: Bool { window != nil }

    init(model: SetupModel) {
        self.model = model
        super.init()
        watchNeeded()
    }

    private func watchNeeded() {
        let needed = withObservationTracking {
            model.needed
        } onChange: { [weak self] in
            Task { @MainActor in self?.watchNeeded() }
        }
        if needed == true { open() }
    }

    func open(_ item: SetupItem? = nil) {
        if window == nil || item != nil { model.open(item) }
        // A close can still be waiting for a request on the worker.
        guard model.isOpen else { return }
        if window == nil {
            let controls = WizardControls(model: model)
            let window = Window(controls: controls)
            controls.close = { [weak window] in window?.close() }
            window.delegate = self
            self.window = window
            fit(window, centered: true)
        }
        NSApp.activate()
        window?.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ notification: Notification) {
        guard let closed = notification.object as? Window, closed === window else { return }
        model.close()
        window = nil
    }

    func windowDidChangeScreen(_ notification: Notification) {
        if let window = notification.object as? Window { fit(window, centered: false) }
    }

    private func fit(_ window: Window, centered: Bool) {
        guard let area = (window.screen ?? NSScreen.main)?.visibleFrame else { return }
        let height = min(680, max(330, area.height - 32))
        let origin = centered ? NSPoint(x: area.midX - 260, y: area.midY - height / 2)
            : NSPoint(x: window.frame.minX, y: min(area.maxY - height, max(area.minY, window.frame.maxY - height)))
        let frame = NSRect(origin: origin, size: NSSize(width: 520, height: height))
        if frame != window.frame { window.setFrame(frame, display: true) }
    }

    private final class Window: NSWindow {
        let controls: WizardControls

        init(controls: WizardControls) {
            self.controls = controls
            super.init(contentRect: NSRect(x: 0, y: 0, width: 520, height: 680),
                       styleMask: .borderless, backing: .buffered, defer: false)
            title = "HubClip"
            isReleasedWhenClosed = false
            isOpaque = false
            backgroundColor = .clear
            hasShadow = true
            isMovableByWindowBackground = true
            let host = NSHostingView(rootView: WizardView(controls: controls))
            host.sizingOptions = []
            contentView = host
        }

        override var canBecomeKey: Bool { true }
        override var canBecomeMain: Bool { true }

        override func performKeyEquivalent(with event: NSEvent) -> Bool {
            if command(event) { return true }
            return super.performKeyEquivalent(with: event)
        }

        override func sendEvent(_ event: NSEvent) {
            if event.type == .leftMouseDown { controls.keyboard = false }
            if event.type == .keyDown {
                let composing = (firstResponder as? NSTextView)?.hasMarkedText() ?? false
                if command(event) { return }
                if !composing {
                    controls.keyboard = true
                    if controls.key(event) { return }
                }
            }
            super.sendEvent(event)
        }

        private func command(_ event: NSEvent) -> Bool {
            if event.isCommandW { close(); return true }
            // There is no Edit menu to give these to the text fields.
            guard event.modifierFlags.intersection([.command, .shift, .option, .control]) == .command,
                  let editor = firstResponder as? NSTextView, !editor.hasMarkedText() else { return false }
            switch event.charactersIgnoringModifiers {
            case "v": editor.paste(nil)
            case "c": editor.copy(nil)
            case "x": editor.cut(nil)
            case "a": editor.selectAll(nil)
            default: return false
            }
            return true
        }
    }
}

struct WizardCloseButton: NSViewRepresentable {
    let controls: WizardControls

    func makeNSView(context: Context) -> NSView {
        let area = NSView()
        if let button = NSWindow.standardWindowButton(.closeButton, for: .titled) {
            button.target = context.coordinator
            button.action = #selector(Coordinator.close)
            button.setAccessibilityLabel(controls.words("Close"))
            button.toolTip = controls.words("Close")
            button.focusRingType = .none
            button.frame.origin = NSPoint(x: (28 - button.frame.width) / 2, y: (28 - button.frame.height) / 2)
            area.addSubview(button)
        }
        return area
    }

    func updateNSView(_ area: NSView, context: Context) {
        guard controls.focus == .close, let button = area.subviews.first,
              let window = area.window, window.firstResponder !== button else { return }
        Task { @MainActor in
            if controls.focus == .close { window.makeFirstResponder(button) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(controls: controls) }

    @MainActor
    final class Coordinator: NSObject {
        let controls: WizardControls

        init(controls: WizardControls) { self.controls = controls }

        @objc func close() { controls.activate(.close) }
    }
}

struct WizardBlur: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.blendingMode = .behindWindow
        view.material = .hudWindow
        view.state = .active
        return view
    }

    func updateNSView(_ view: NSVisualEffectView, context: Context) {}
}
