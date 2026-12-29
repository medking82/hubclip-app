import AppKit
import Carbon.HIToolbox
import HubClipCore
import Observation

@MainActor @Observable
final class WizardControls {
    enum Target: Hashable {
        case close, start, joinCard, otherTV, address, port(Int), digit(Int)
        case row(Int), paste, login, back, skip, second, main

        var isEditor: Bool {
            switch self {
            case .address, .digit: true
            default: false
            }
        }
    }

    let model: SetupModel
    let words: WizardWords
    let sample: Bool
    var close: () -> Void = {}
    var focus: Target?
    var keyboard = false
    var address: String
    var port = 1
    var digits: [String]
    var pasteAllowed: Bool
    var login: Bool
    var loginFailed = false

    init(model: SetupModel, words: WizardWords = WizardWords(),
         sample: Bool = false, address: String = "", digits: String = "",
         pasteAllowed: Bool = false, login: Bool = false) {
        self.model = model
        self.words = words
        self.sample = sample
        self.address = address
        self.digits = (Array(digits.prefix(6)).map(String.init) + Array(repeating: "", count: 6)).prefix(6).map { $0 }
        self.pasteAllowed = pasteAllowed
        self.login = login
    }

    var view: SetupView { model.view }
    var hasBack: Bool {
        switch view.step {
        case .tvSearch, .tvFound, .tvAllow, .tvNone, .hdmiPick, .hdmiTry, .learn, .learnNone, .code, .join, .check: true
        default: false
        }
    }
    var skip: String? {
        switch view.step {
        case .hdmiTry, .learned, .check: nil
        case .welcome: words("Just use the clipboard here")
        case .learnTrace: words("Don't follow the button")
        default: words("Skip This Step")
        }
    }
    var primary: (String, SetupAsk)? {
        switch view.step {
        case .tvFound: (words("Connect"), .useTv(0))
        case .tvNone: address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? (words("Search Again"), .findTv)
            : (words("Connect"), .useAddress(address.trimmingCharacters(in: .whitespacesAndNewlines)))
        case .hdmi: (words("Yes"), .confirmInput)
        case .hdmiPick: (words("Switch and See"), .tryInput(UInt8(port)))
        case .hdmiTry: (words("I See It"), .sawIt)
        case .learnNone: (words("Press Again"), .learn)
        case .learned: (words("Continue"), .showDigits)
        case .learnTrace: (words("Use It Anyway"), .acceptReplug)
        case .code where view.digitsOver: (words("New Digits"), .newDigits)
        case .join: (words("Join"), .join(digits.joined()))
        case .check: (words("Done"), .close)
        default: nil
        }
    }
    var secondary: (String, SetupAsk)? {
        switch view.step {
        case .hdmi: (words("No, let me choose"), .pickInput)
        case .learned: (words("Press Again"), .learn)
        case .code where !view.digitsOver: (words("New Digits"), .newDigits)
        default: nil
        }
    }
    var trouble: String {
        if model.failed { return words("HubClip isn't answering. Trying again.") }
        if let trouble = view.trouble, !view.digitsOver { return words.trouble(trouble) }
        return view.step == .check && loginFailed ? words.trouble(.couldNotSave) : ""
    }

    func enabled(_ target: Target) -> Bool {
        if target == .close || target == .login { return true }
        if model.locked { return false }
        return target != .main || view.step != .join || digits.allSatisfy { !$0.isEmpty }
    }

    func refreshSystemRows() {
        guard !sample, view.step == .check else { return }
        pasteAllowed = Paste.allowed
        login = LoginItem.enabled
    }

    func setLogin(_ on: Bool) {
        guard !sample else { return }
        LoginItem.enabled = on
        login = LoginItem.enabled
        loginFailed = login != on
    }

    func activate(_ target: Target) {
        guard !sample, enabled(target) else { return }
        switch target {
        case .close: close()
        case .start: model.send(.findTv)
        case .joinCard: model.send(.goJoin)
        case .otherTV: model.send(.notThisTv)
        case let .port(n): port = n
        case let .row(n): model.open([.tv, .input, .hub, .peer][n])
        case .paste: openPermissionPane("Privacy_Accessibility")
        case .login: setLogin(!login)
        case .back: model.send(.back)
        case .skip: model.send(.skip)
        case .second:
            if let (_, ask) = secondary { model.send(ask) }
        case .main:
            if let (_, ask) = primary {
                if ask == .close { close() } else { model.send(ask) }
            }
        case .address, .digit: break
        }
    }

    func pageChanged() {
        guard !sample else { return }
        switch view.step {
        case .tvNone: address = ""
        case .join: digits = Array(repeating: "", count: 6)
        case .hdmiPick: port = min(4, max(1, Int(view.input ?? 1)))
        default: break
        }
        refreshSystemRows()
        focusPage()
    }

    func focusPage() {
        guard !sample else { return }
        let first: Target? = switch view.step {
        case .welcome: .start
        case .tvNone: .address
        case .hdmiPick: .port(port)
        case .join: .digit(0)
        default: nil
        }
        focus = [first, primary == nil ? nil : .main, secondary == nil ? nil : .second,
                 hasBack ? .back : nil, .close].compactMap { $0 }.first { enabled($0) }
    }

    private var targets: [Target] {
        var items: [Target] = [.close]
        switch view.step {
        case .welcome: items += [.start, .joinCard]
        case .tvFound: items += [.otherTV]
        case .tvNone: items += [.address]
        case .hdmiPick: items += (1...4).map(Target.port)
        case .join: items += (0..<6).map(Target.digit)
        case .check:
            items += view.checked.indices.filter { !view.checked[$0] }.map(Target.row)
            if !pasteAllowed { items += [.paste] }
            items += [.login]
        default: break
        }
        if hasBack { items += [.back] }
        if skip != nil { items += [.skip] }
        if secondary != nil { items += [.second] }
        if primary != nil { items += [.main] }
        return items.filter { enabled($0) }
    }

    func key(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.intersection([.command, .option, .control]).isEmpty else { return false }
        let key = Int(event.keyCode)
        // A key held down must not run through several pages.
        if event.isARepeat, [kVK_Return, kVK_ANSI_KeypadEnter, kVK_Escape].contains(key) || key == kVK_Space && focus?.isEditor != true { return true }
        switch key {
        case kVK_Tab:
            let items = targets
            let backward = event.modifierFlags.contains(.shift)
            let index = focus.flatMap { items.firstIndex(of: $0) } ?? (backward ? 0 : items.count - 1)
            focus = items[(index + (backward ? items.count - 1 : 1)) % items.count]
            return true
        case kVK_Return, kVK_ANSI_KeypadEnter:
            if let focus, !focus.isEditor, focus != .login { activate(focus) }
            else if primary != nil { activate(.main) }
            else { return false }
            return true
        case kVK_Escape:
            activate(hasBack ? .back : .close)
            return true
        case kVK_Space:
            guard let focus, !focus.isEditor else { return false }
            activate(focus)
            return true
        case kVK_LeftArrow, kVK_RightArrow, kVK_UpArrow, kVK_DownArrow:
            switch focus {
            case let .port(n):
                let previous = [kVK_LeftArrow, kVK_UpArrow].contains(Int(event.keyCode))
                port = (n + (previous ? 2 : 0)) % 4 + 1
                focus = .port(port)
            case let .digit(i) where Int(event.keyCode) == kVK_LeftArrow:
                focus = .digit(max(0, i - 1))
            case let .digit(i) where Int(event.keyCode) == kVK_RightArrow:
                focus = .digit(min(5, i + 1))
            default: return false
            }
            return true
        case kVK_Delete:
            guard case let .digit(i) = focus else { return false }
            if enabled(.digit(i)) {
                let previous = max(0, i - 1)
                digits[digits[i].isEmpty ? previous : i] = ""
                focus = .digit(previous)
            }
            return true
        default: return false
        }
    }

    func insert(_ text: String, at index: Int) {
        guard enabled(.digit(index)) else { return }
        let characters = text.filter { !($0.isASCII && $0.isWhitespace) }
        guard characters.count == 1 || characters.count == 6 else { return }
        let values = characters.compactMap { character -> String? in
            guard let scalar = character.unicodeScalars.first, character.unicodeScalars.count == 1 else { return nil }
            switch scalar.value {
            case 48...57: return String(scalar.value - 48)
            case 0xFF10...0xFF19: return String(scalar.value - 0xFF10)
            default: return nil
            }
        }
        guard values.count == characters.count else { return }
        let start = values.count == 6 ? 0 : index
        digits.replaceSubrange(start..<(start + values.count), with: values)
        focus = .digit(min(5, start + values.count))
    }
}
