import Foundation
import HubClipCore

struct WizardWords {
    let language: String
    private let bundle: Bundle?

    init(language: String = Locale.preferredLanguages.first ?? "en") {
        self.language = language
        guard language.hasPrefix("zh") else {
            bundle = nil
            return
        }
        var path = Bundle.main.path(forResource: "zh-Hans", ofType: "lproj")
        #if DEBUG
            // A SwiftPM debug executable can draw before it is put in an app bundle.
            if path == nil {
                path = URL(filePath: #filePath).deletingLastPathComponent()
                    .deletingLastPathComponent().deletingLastPathComponent()
                    .appending(path: "Resources/zh-Hans.lproj").path
            }
        #endif
        bundle = path.flatMap(Bundle.init(path:))
    }

    func callAsFunction(_ key: String, _ args: CVarArg...) -> String {
        let fallback = switch key {
        case "Back (hub)": "Back"
        case "Ready (mark)": "Ready"
        default: key
        }
        let format = bundle?.localizedString(forKey: key, value: fallback, table: nil) ?? fallback
        return args.isEmpty ? format : String(format: format, locale: Locale(identifier: language), arguments: args)
    }

    func title(_ view: SetupView) -> String {
        switch view.step {
        case .welcome: self("Make the TV follow the hub button")
        case .tvSearch: self("Looking for your screens")
        case .tvFound:
            view.tvs.count + view.monitors.count == 1 ? self("Found 1 screen")
                : self("Found %lld screens", Int64(view.tvs.count + view.monitors.count))
        case .tvAllow: self("Choose Allow with the remote")
        case .tvNone: self("No TV found")
        case .hdmi: self("Are you seeing this window on that TV?")
        case .monitorInput: self("Are you seeing this window on this monitor?")
        case .monitorSilent: self("The monitor didn't answer")
        case .hdmiPick, .monitorPick: self("Which input is this computer on?")
        case .hdmiTry: self("Can you see this window on the TV?")
        case .learn where view.presses == 0: self("Press the hub's button 4 times")
        case .learn where view.settling: self("Got it, one moment")
        case .learn: self("Press again, %lld to go", Int64(max(0, 4 - Int(view.presses))))
        case .learned: self("The button is known")
        case .learnNone: self("The hub did nothing")
        case .learnTrace: self("This hub's button looks like a pulled cable")
        case .code where view.digitsOver: self("These digits have run out")
        case .code: self("Remember these 6 digits")
        case .join: self("Type the 6 digits from the other computer")
        case .check:
            switch view.missing {
            case 0: self("Ready")
            case 1: self("1 thing left to set up")
            case 3: self("The clipboard is ready")
            case let n: self("%lld things left to set up", Int64(n))
            }
        }
    }

    func body(_ view: SetupView) -> String {
        switch view.step {
        case .welcome: self("Have the TV remote at hand. You can skip any step and do it later in Settings.")
        case .tvSearch: self("A monitor is found when it is plugged into this computer. A TV must be on and in the same network; LG webOS TVs work for now.")
        case .tvFound: self("The screens you choose follow the hub's button.")
        case .tvAllow: self("The TV is asking whether HubClip may switch its picture. You only allow it once.")
        case .hdmi: self("The TV says it is showing %1$@. If so, this computer is on %1$@.", view.hdmiName)
        case .monitorInput:
            self("%1$@ says it is showing %2$@. If so, this computer is on %2$@.", view.monitorName(self), view.monitorInput.map { input($0) } ?? "?")
        case .monitorPick:
            self("See which socket of %@ the video cable is in; its name is printed next to it.", view.monitorName(self))
        case .hdmiPick: self("The number is printed next to the socket. Not sure? Try one; a wrong one switches back by itself.")
        case .hdmiTry: self("The TV is now on %@. If you can't see it, just wait; it switches back.", view.hdmiName)
        case .learn: self("Keyboard and mouse go to the other computer and back, twice. The picture stays here.")
        case .learned: self("All four changes agreed. From now on only the button switches the TV, not starting up, plugging in or waking.")
        case .learnTrace: self("When it switches away, it leaves no device on this computer. You can use it, but the TV may also switch when you plug the cable back in.")
        case .code where view.digitsOver: self("Get new digits, then type them on the other computer.")
        case .join: self("The TV and button settings come along, and both start sharing the clipboard.")
        case .check where !view.screens.isEmpty && !view.onlyTV:
            switch view.screens.count {
            case 1: self("Press the hub's button, then again. Does the screen follow?")
            case 2: self("Press the hub's button, then again. Do both screens follow?")
            case let n: self("Press the hub's button, then again. Do all %lld screens follow?", Int64(n))
            }
        case .check where view.missing == 0: self("Try the hub's button; the TV follows.")
        case .check: self("It works now; the rest can be done later in Settings.")
        case .tvNone, .monitorSilent, .learnNone, .code: ""
        }
    }

    func list(_ step: SetupStep) -> [String] {
        let keys = switch step {
        case .tvNone: [
            "Is the TV on? It can't be found in standby.",
            "Are the TV and computer in the same network?",
            "Is it an LG webOS TV? Others don't work yet.",
        ]
        case .monitorSilent: [
            "In the monitor's own menu, find DDC/CI and turn it on.",
            "Using a dock or an adapter? Try plugging it straight into the computer.",
            "Some monitors can't be switched by a computer, only with their own buttons.",
        ]
        case .learnNone: [
            "Are the hub's two cables in the two computers?",
            "Is the other computer on?",
            "Was it the button that switches computers? Some hubs also have a power button.",
        ]
        case .code: [
            "Press the hub's button to take keyboard and mouse to the other computer.",
            "Switch the TV there with the remote, just this once.",
            "Open HubClip there and choose Join the other computer.",
        ]
        default: [String]()
        }
        return keys.map { self($0) }
    }

    func trouble(_ trouble: SetupTrouble) -> String {
        switch trouble {
        case .notAllowed: self("The TV didn't allow it. You can connect again.")
        case .tvUnreachable: self("Can't reach that TV. Check the address.")
        case .wrongDigits(1): self("Wrong digits, 1 try left.")
        case let .wrongDigits(n): self("Wrong digits, %lld tries left.", Int64(n))
        case .digitsOver: self("These digits no longer work. Get new ones.")
        case .noPeer: self("Can't find the other computer. Is it still showing digits?")
        case .couldNotSave: self("Couldn't save the settings. Try again.")
        case .monitorsAlike: self("Two monitors look exactly the same, so HubClip can't tell them apart.")
        case .other: self("That didn't work. Try again.")
        }
    }

    /// A monitor's input, by the name printed next to the socket.
    func input(_ code: UInt8, short: Bool = false) -> String {
        guard let name = monitorInputName(input: code) else { return self("Input %lld", Int64(code)) }
        return short ? name.replacingOccurrences(of: "DisplayPort", with: "DP") : name
    }

    func input(of screen: Screen) -> String {
        screen.id == .tv ? "HDMI \(screen.input)" : input(screen.input)
    }
}

extension SetupView {
    var digitsOver: Bool { step == .code && digits == nil && trouble == .digitsOver }
    var tvName: String { tv ?? "" }
    var hdmiName: String { input.map { "HDMI \($0)" } ?? "?" }
    var asksMonitor: Bool { [.monitorInput, .monitorPick, .monitorSilent].contains(step) }
    var onlyTV: Bool { screens.count == 1 && screens[0].id == .tv }
    func monitorName(_ words: WizardWords) -> String { monitor ?? words("the monitor") }
    /// Screens, the hub's button and the other computer.
    var checked: [Bool] { [!screens.isEmpty, done.hub, done.peer] }
    var missing: Int { checked.count { !$0 } }
}
