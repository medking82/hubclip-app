import AppKit
import Carbon.HIToolbox
import HubClipCore

@MainActor
enum Paste {
    /// Asks about key presses themselves: from macOS 27.3 an app allowed to
    /// control only chosen apps counts as trusted but cannot send any.
    static var allowed: Bool { CGPreflightPostEventAccess() }

    private static var asked = false

    /// Asks macOS to show its own permission request.
    static func askPermission() {
        asked = true
        var options: [CFString: Any] = ["AXTrustedCheckOptionPrompt" as CFString: true]
        if #available(macOS 27.3, *) {
            options[kAXTrustedCheckOptionTargetBundleIdentifier] = kAXTrustedCheckTargetAllApplications
        }
        _ = AXIsProcessTrustedWithOptions(options as CFDictionary)
    }

    /// Pastes into the app in front, one after another. The panel never takes
    /// over as the active app, so that is still the one the user was in.
    static func paste(_ clips: [Clip], with model: ClipModel) {
        guard allowed else {
            if let first = clips.first { model.copy(first) }
            Notice.show("Copied. Press ⌘V to paste.")
            // Once is enough; the settings window keeps a button for it.
            return asked ? () : askPermission()
        }
        Task {
            for (i, clip) in clips.enumerated() {
                // The other app reads the clipboard after the key press.
                if i > 0 { try? await Task.sleep(for: .milliseconds(250)) }
                model.copy(clip)
                press(CGKeyCode(kVK_ANSI_V), .maskCommand)
            }
        }
    }

    private static func press(_ key: CGKeyCode, _ flags: CGEventFlags) {
        let source = CGEventSource(stateID: .combinedSessionState)
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: source, virtualKey: key, keyDown: down)
            event?.flags = flags
            event?.post(tap: .cghidEventTap)
        }
    }
}

/// Control-Command-V, from any app.
@MainActor
final class HotKey {
    private var key: EventHotKeyRef?
    private let action: () -> Void

    init(_ action: @escaping () -> Void) {
        self.action = action
        var type = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, _, me in
            guard let me else { return noErr }
            let address = Int(bitPattern: me)
            MainActor.assumeIsolated {
                Unmanaged<HotKey>.fromOpaque(UnsafeRawPointer(bitPattern: address)!).takeUnretainedValue().action()
            }
            return noErr
        }, 1, &type, Unmanaged.passUnretained(self).toOpaque(), nil)
        RegisterEventHotKey(UInt32(kVK_ANSI_V), UInt32(cmdKey | controlKey), EventHotKeyID(signature: 0x4855_4243, id: 1), GetApplicationEventTarget(), 0, &key)
    }
}
