import AppKit
import HubClipCore
import SwiftUI

@main
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private let hub = HubModel()
    private let clips = ClipModel()
    private let updates = UpdateModel()
    private var setup: SetupWindow?
    private var item: NSStatusItem?
    private var panel: PanelController?
    private var hotKey: HotKey?
    private var settings: NSWindow?
    private let room = Room()

    static func main() {
        let app = NSApplication.shared
        let delegate = AppDelegate()
        app.delegate = delegate
        app.setActivationPolicy(.accessory)
        withExtendedLifetime(delegate) { app.run() }
    }

    func applicationDidFinishLaunching(_: Notification) {
        #if DEBUG
            // Must not take the running app's place on the link.
            if Snapshot.runIfAsked(hub: hub) { return }
        #endif
        Preferences.registerDefaults()
        guard OnlyCopy.claim() else { exit(0) } // The login service leaves it at that.
        let core = Result { try Core.open() }
        hub.start(core: core)
        LoginItem.settle()
        let running = try? core.get()
        let store = clips.start(core: running)
        if let running, let store, let model = try? SetupModel(core: running, clips: store) {
            setup = SetupWindow(model: model)
        }
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.target = self
        item.button?.action = #selector(clicked)
        item.button?.sendAction(on: [.leftMouseDown, .rightMouseUp])
        item.button?.setAccessibilityLabel("HubClip")
        self.item = item
        drawIcon()
        panel = PanelController(hub: hub, clips: clips) { [weak self] in self?.showSettings() }
        // The first thing to know when pasting does not work.
        FileHandle.standardError.write(Data("version \(updates.version), may paste: \(Paste.allowed)\n".utf8))
        updates.start { [weak self] in
            self.map { $0.panel?.isOpen != true && $0.settings?.isVisible != true && $0.setup?.isOpen != true } ?? true
        }
        hotKey = HotKey { [weak self] in self?.togglePanel() }
        OnlyCopy.whenAsked(self, #selector(showPanel))
    }

    /// Opening HubClip again while it runs.
    func applicationShouldHandleReopen(_: NSApplication, hasVisibleWindows _: Bool) -> Bool {
        showPanel()
        return false
    }

    @objc private func showPanel() {
        panel?.show(below: icon)
    }

    /// Redraws the icon each time the hub moves.
    private func drawIcon() {
        withObservationTracking {
            item?.button?.image = HubIcon.menuBar(hub.side)
        } onChange: { [weak self] in
            Task { @MainActor in self?.drawIcon() }
        }
    }

    @objc private func clicked() {
        guard NSApp.currentEvent?.type == .rightMouseUp else { return togglePanel() }
        let menu = NSMenu()
        menu.addItem(withTitle: String(localized: "Settings…"), action: #selector(showSettings), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: String(localized: "Quit HubClip"), action: #selector(NSApplication.terminate), keyEquivalent: "")
        item?.menu = menu
        item?.button?.performClick(nil)
        item?.menu = nil
    }

    /// Where the menu bar icon is.
    private var icon: NSRect? {
        item?.button.flatMap { button in button.window?.convertToScreen(button.convert(button.bounds, to: nil)) }
    }

    private func togglePanel() {
        panel?.toggle(below: icon)
    }

    @objc private func measure() {
        if let area = (settings?.screen ?? NSScreen.main)?.visibleFrame { room.height = Fit.settings(in: area.size) }
    }

    @objc private func showSettings() {
        measure()
        if settings == nil {
            let openSetup: ((SetupItem?) -> Void)? = setup.map { wizard in { wizard.open($0) } }
            let view = SettingsView(hub: hub, clips: clips, updates: updates, room: room, openSetup: openSetup) { [weak self] in
                if let self, let settings { panel?.preview(beside: settings) }
            }
            let window = SettingsWindow(contentViewController: NSHostingController(rootView: view))
            window.title = String(localized: "HubClip Settings")
            window.styleMask = [.titled, .closable]
            window.isReleasedWhenClosed = false
            window.center()
            settings = window
            for change in [NSWindow.didChangeScreenNotification, NSApplication.didChangeScreenParametersNotification] {
                NotificationCenter.default.addObserver(self, selector: #selector(measure), name: change, object: nil)
            }
        }
        NSApp.activate()
        settings?.makeKeyAndOrderFront(nil)
    }
}

/// Without a menu bar of its own, HubClip has no Close command to give ⌘W to.
private final class SettingsWindow: NSWindow {
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if super.performKeyEquivalent(with: event) { return true }
        guard event.isCommandW else { return false }
        performClose(nil)
        return true
    }
}

extension NSEvent {
    var isCommandW: Bool {
        modifierFlags.intersection([.command, .shift, .option, .control]) == .command && charactersIgnoringModifiers == "w"
    }
}
