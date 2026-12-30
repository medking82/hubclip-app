import HubClipCore
import SwiftUI

struct SettingsView: View {
    let hub: HubModel
    let clips: ClipModel
    let updates: UpdateModel
    let room: Room
    var openSetup: ((SetupItem?) -> Void)?
    var sample = false
    /// Shows the panel, which is what the transparency changes.
    var preview: () -> Void = {}
    @AppStorage(Preferences.updates) private var updatesAutomatically = true
    @State private var opensAtLogin = false
    @AppStorage(Preferences.transparency) private var transparency = 0.3
    @AppStorage(Preferences.limit) private var limit = 200
    @AppStorage(Preferences.skipsPrivate) private var skipsPrivate = true
    @AppStorage(Preferences.clearsAtLogin) private var clearsAtLogin = true
    @State private var keep = 200.0
    @State private var canPaste = false

    var body: some View {
        Capped(width: 480, limit: room.height) { form }
            .fixedSize()
    }

    private var form: some View {
        Form {
            Section("Appearance") {
                LabeledContent {
                    HStack {
                        Slider(value: Binding { 1 - transparency } set: { transparency = 1 - $0 }, in: 0 ... 1).labelsHidden().frame(width: 160)
                        NumberField(name: "Opacity", unit: "%", range: 0 ... 100, value: Binding { Int(((1 - transparency) * 100).rounded()) } set: { transparency = Double(100 - $0) / 100 })
                    }
                } label: {
                    Text("Opacity")
                    Text("100% is solid.")
                }
                .onChange(of: transparency) { preview() }
            }
            Section("Clipboard") {
                LabeledContent("Open the clipboard") { Text(verbatim: "⌃⌘V") }
                Toggle(isOn: $skipsPrivate) {
                    Text("Skip passwords")
                    Text("What password managers mark as private is not recorded.")
                }
                LabeledContent {
                    HStack {
                        // Applied on release: dragging past a low number must not delete anything.
                        Slider(value: Binding { keep } set: { keep = ($0 / 5).rounded() * 5 }, in: 5 ... 200) { dragging in
                            if !dragging { limit = Int(keep) }
                        }
                        .labelsHidden().frame(width: 160)
                        NumberField(name: "Keep", unit: "items", range: 5 ... 200, value: Binding { Int(keep) } set: { keep = Double($0); limit = $0 })
                    }
                } label: {
                    Text("Keep")
                    Text("Pinned items always stay.")
                }
                .onAppear { keep = Double(limit) }
                .onChange(of: limit) { _, limit in clips.setLimit(limit) }
                if let linked = clips.linked {
                    LabeledContent {
                        if let openSetup { Button("Add Another") { openSetup(.peer) } }
                    } label: {
                        Text("Other computer")
                        Text(linked ? "Connected" : "Not connected")
                    }
                }
                Toggle(isOn: $clearsAtLogin) {
                    Text("Clear at login")
                    Text("After each login or restart the history starts empty. Pinned items stay.")
                }
                Button("Clear All but Pinned", role: .destructive) { clips.clear() }
                if clips.needsPermission {
                    permission("Reading what you copy", "macOS asks each time until you allow it.", "Privacy_Pasteboard")
                }
                if !canPaste {
                    permission("Pasting for you", canPasteHint, "Privacy_Accessibility")
                }
            }
            Section("Screens") {
                ForEach(hub.screens, id: \.id) { row($0) }
                if let openSetup {
                    LabeledContent("Add a Screen") { Button("Search (screens)") { openSetup(.screens) } }
                }
            }
            Section("HubClip") {
                if let openSetup {
                    LabeledContent("Setup") { Button("Open") { openSetup(nil) } }
                }
                Toggle("Open at login", isOn: Binding { opensAtLogin } set: {
                    guard !sample else { return }
                    LoginItem.enabled = $0
                    opensAtLogin = LoginItem.enabled
                })
                if updates.supported {
                    Toggle(isOn: $updatesAutomatically) {
                        Text("Update automatically")
                        Text("Installs new versions while you are not using HubClip.")
                    }
                    LabeledContent {
                        Button("Check Now") { updates.look() }
                    } label: {
                        Text("Version")
                        Text(verbatim: updates.words)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .scrollBounceBehavior(.basedOnSize)
        .onAppear { readSystemSettings() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            readSystemSettings()
            if !sample { clips.checkPermission() }
        }
    }

    private func row(_ screen: Screen) -> some View {
        let words = WizardWords()
        let isTV = screen.id == .tv
        let input = words.input(of: screen)
        return LabeledContent {
            HStack(spacing: 10) {
                if isTV, screen.enabled { Button("Pair Again") { hub.pairTelevision() } }
                Button { hub.remove(screen.id) } label: { Image(systemName: "trash") }
                    .buttonStyle(.borderless)
                    .help(words("Remove %@", screen.name))
                    .accessibilityLabel(words("Remove %@", screen.name))
                // The core owns the state, also after an error.
                Toggle(isOn: Binding { screen.enabled } set: { hub.follow(screen.id, $0) }) {
                    Text(verbatim: words("Let %@ follow the hub's button", screen.name))
                }
                .toggleStyle(.switch)
                .controlSize(.mini)
                .labelsHidden()
            }
            .disabled(hub.busy)
        } label: {
            Text(verbatim: screen.name).lineLimit(1)
            Text(verbatim: isTV ? "\(words("LG TV")) · \(input)" : "\(words("Monitor")) · \(input) · \(words("experimental"))")
            if isTV, screen.enabled {
                switch hub.television {
                case .connecting: Text("Connecting")
                case .connected: Text("Connected")
                case let .unreachable(reason): Text(verbatim: reason)
                }
            }
        }
    }

    private func readSystemSettings() {
        guard !sample else { return }
        canPaste = Paste.allowed
        opensAtLogin = LoginItem.enabled
    }

    private var canPasteHint: LocalizedStringKey {
        if #available(macOS 27.3, *) {
            "Allow HubClip under System & App Protection Override, for all apps. Until then it only copies and you press ⌘V."
        } else {
            "Without it, HubClip only copies and you press ⌘V."
        }
    }

    private func permission(_ title: LocalizedStringKey, _ why: LocalizedStringKey, _ pane: String) -> some View {
        LabeledContent {
            Button("Open System Settings") {
                if !sample { openPermissionPane(pane) }
            }
        } label: {
            Text(title)
            Text(why)
        }
    }
}

@MainActor
func openPermissionPane(_ pane: String) {
    if pane == "Privacy_Accessibility" { Paste.askPermission() }
    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!)
}

/// A number beside its slider. Applied on Return or on leaving the field, so
/// half-typed numbers do nothing; out of range goes to the nearest end.
private struct NumberField: View {
    let name: LocalizedStringKey
    let unit: LocalizedStringKey
    let range: ClosedRange<Int>
    @Binding var value: Int
    @State private var text = ""
    @FocusState private var typing: Bool

    var body: some View {
        HStack(spacing: 4) {
            TextField(name, text: $text)
                .labelsHidden().textFieldStyle(.roundedBorder)
                .multilineTextAlignment(.trailing).monospacedDigit()
                .frame(width: 48)
                .focused($typing)
                .onSubmit(apply)
            Text(unit).foregroundStyle(.secondary).fixedSize().frame(minWidth: 18, alignment: .leading)
        }
        .onAppear { text = String(value) }
        .onChange(of: value) { text = String(value) }
        .onChange(of: typing) { if !typing { apply() } }
    }

    private func apply() {
        // Full-width digits, as Chinese input methods may type, count too.
        let digits = text.compactMap(\.wholeNumberValue).prefix(6)
        if !digits.isEmpty {
            let typed = digits.reduce(0) { $0 * 10 + $1 }
            value = min(max(typed, range.lowerBound), range.upperBound)
        }
        text = String(value)
    }
}
