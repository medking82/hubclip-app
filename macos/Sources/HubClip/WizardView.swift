import AppKit
import HubClipCore
import SwiftUI

struct WizardView: View {
    @Bindable var controls: WizardControls
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.accessibilityReduceMotion) var still
    @FocusState var nativeFocus: WizardControls.Target?

    var colors: WizardColors { WizardColors(dark: scheme == .dark) }
    var words: WizardWords { controls.words }
    var view: SetupView { controls.view }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 28, style: .continuous)
        VStack(spacing: 0) {
            WizardCloseButton(controls: controls)
                .frame(width: 28, height: 28)
                .overlay { ring(.close, radius: 14) }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.leading, -10)
                .frame(height: 48)
            WizardPicture(view: view, found: controls.chosenScreens, words: words, colors: colors, still: still || controls.sample)
            ScrollViewReader { scroll in
                ScrollView {
                    page
                        .padding(.top, 18)
                        .padding(.bottom, 4)
                        .padding(.horizontal, 6)
                }
                .padding(.horizontal, -6)
                .scrollBounceBehavior(.basedOnSize)
                // With a mouse the bar would take room and show a pale track. A row cut in half tells enough.
                .scrollIndicators(.never)
                .onChange(of: controls.focus) {
                    if controls.keyboard, let target = controls.focus { scroll.scrollTo(target) }
                }
            }
            .id(view.step)
            footer
        }
        .padding(.horizontal, 28)
        .padding(.bottom, 24)
        .frame(width: 520)
        .frame(maxHeight: .infinity)
        .foregroundStyle(colors.ink)
        .background {
            ZStack {
                if !solid && !controls.sample { WizardBlur() }
                colors.window.opacity(solid ? 1 : colors.windowAlpha)
            }
        }
        .clipShape(shape)
        .overlay { shape.strokeBorder(colors.edge, lineWidth: 1).allowsHitTesting(false) }
        .onAppear { controls.pageChanged(); syncFocus() }
        .onChange(of: view.step) { controls.pageChanged(); syncFocus() }
        .onChange(of: view.monitor) {
            // One monitor can follow another on the same page.
            if view.asksMonitor { controls.pageChanged(); syncFocus() }
        }
        .onChange(of: view.tvs + [""] + view.monitors) {
            if view.step == .tvFound { controls.pageChanged(); syncFocus() }
        }
        .onChange(of: view.digitsOver) { controls.focusPage() }
        .onChange(of: controls.focus) { syncFocus() }
        .onChange(of: nativeFocus) {
            if nativeFocus == .address, view.step == .tvNone {
                controls.focus = .address
            }
        }
        .onChange(of: announcement) { _, message in
            if !controls.sample, !message.isEmpty {
                AccessibilityNotification.Announcement(message).post()
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            controls.refreshSystemRows()
        }
    }

    private var announcement: String {
        [words.title(view), words.body(view), view.step == .tvFound ? (view.tvs + view.monitors).joined(separator: ", ") : "",
         view.monitorBusy ? words("Asking the monitor") : "",
         view.step == .join && controls.model.locked ? words("Joining") : "", controls.trouble]
            .filter { !$0.isEmpty }.joined(separator: " ")
    }

    private func syncFocus() {
        guard !controls.sample else { return }
        switch controls.focus {
        case .close, .digit: nativeFocus = nil
        default: nativeFocus = controls.focus
        }
    }

    private var page: some View {
        VStack(alignment: .leading, spacing: 8) {
            line(words.title(view), 25, 34, weight: .semibold).accessibilityAddTraits(.isHeader)
            if !words.body(view).isEmpty { line(words.body(view), 15, 24).foregroundStyle(colors.dim) }
            extra
            if view.monitorBusy { pulse("Asking the monitor", top: 8) }
            if !controls.trouble.isEmpty {
                line(controls.trouble, 15, 24, weight: .semibold).padding(.top, 8)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var footer: some View {
        HStack(spacing: 6) {
            if controls.hasBack {
                pill(words("Back"), .back, kind: .quiet).padding(.leading, -12)
            }
            if let skip = controls.skip {
                pill(skip, .skip, kind: .quiet).padding(.leading, controls.hasBack ? 0 : -12)
            }
            Spacer(minLength: 0)
            if let (label, _) = controls.secondary { pill(label, .second) }
            if let (label, _) = controls.primary { pill(label, .main, kind: .main) }
        }
        .frame(height: 44)
    }

    enum Pill { case main, quiet, normal, small }

    func pill(_ label: String, _ target: WizardControls.Target, kind: Pill = .normal) -> some View {
        control(target, radius: kind == .small ? 17 : 22, quiet: kind == .quiet) {
            Text(label)
                .font(.system(size: kind == .small ? 14 : 15,
                              weight: kind == .main ? .semibold : kind == .quiet ? .regular : .medium))
                .foregroundStyle(kind == .main ? colors.onMain : kind == .quiet ? colors.dim : colors.ink)
                .fixedSize()
                .padding(.horizontal, kind == .small ? 15 : kind == .quiet ? 12 : 22)
                .frame(height: kind == .small ? 34 : 44)
                .background(kind == .main ? colors.ink : kind == .quiet ? .clear : colors.soft, in: Capsule())
        }
    }

    func control<Label: View>(_ target: WizardControls.Target, radius: CGFloat, quiet: Bool = false,
                              @ViewBuilder _ label: () -> Label) -> some View {
        Button {
            controls.focus = target
            controls.activate(target)
        } label: {
            label().contentShape(RoundedRectangle(cornerRadius: radius))
        }
        .buttonStyle(WizardButtonStyle(radius: radius, hover: quiet ? colors.softer : .clear, still: still || controls.sample))
        .focusable(interactions: .activate)
        .focused($nativeFocus, equals: target)
        .focusEffectDisabled()
        .overlay { ring(target, radius: radius) }
        .disabled(!controls.enabled(target))
        .opacity(controls.enabled(target) ? 1 : 0.55)
        .id(target)
    }

    func addressField(_ title: String) -> some View {
        TextField(title, text: $controls.address, prompt: Text(words("For example 192.0.2.10")).foregroundStyle(colors.dim))
            .textFieldStyle(.plain)
            .font(.system(size: 15))
            .accessibilityLabel(title)
            .focused($nativeFocus, equals: .address)
            .focusEffectDisabled()
            .padding(.horizontal, 18)
            .frame(height: 44)
            .background(colors.soft, in: Capsule())
            .overlay { ring(.address, radius: 22) }
            .disabled(!controls.enabled(.address))
            .opacity(controls.enabled(.address) ? 1 : 0.55)
            .id(WizardControls.Target.address)
    }

    func ring(_ target: WizardControls.Target, radius: CGFloat) -> some View {
        RoundedRectangle(cornerRadius: radius)
            .inset(by: -4)
            .strokeBorder(colors.blue, lineWidth: 2)
            .opacity(controls.keyboard && controls.focus == target ? 1 : 0)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    func line(_ value: String, _ size: CGFloat, _ height: CGFloat, weight: Font.Weight = .regular) -> some View {
        let font = NSFont.systemFont(ofSize: size)
        let extra = max(0, height - ceil(font.ascender - font.descender + font.leading))
        return Text(value).font(.system(size: size, weight: weight))
            .lineSpacing(extra)
            .padding(.vertical, extra / 2)
            .frame(minHeight: height)
            .fixedSize(horizontal: false, vertical: true)
    }
}

struct WizardColors {
    let dark: Bool
    var blue: Color { rgb(dark ? 0x3d9bff : 0x0a7cff) }
    var ink: Color { rgb(dark ? 0xf3f3f4 : 0x1b1c1e) }
    var dim: Color { rgb(dark ? 0xc3c5c9 : 0x4b4d51) }
    var soft: Color { (dark ? Color.white : ink).opacity(dark ? 0.14 : 0.1) }
    var softer: Color { (dark ? Color.white : ink).opacity(dark ? 0.07 : 0.055) }
    var edge: Color { (dark ? Color.white : ink).opacity(0.14) }
    var window: Color { rgb(dark ? 0x292a2d : 0xdee0e2) }
    var windowAlpha: Double { dark ? 0.95 : 0.93 }
    var onMain: Color { rgb(dark ? 0x1b1c1e : 0xf7f7f7) }

    private func rgb(_ value: Int) -> Color {
        Color(red: Double(value >> 16) / 255, green: Double((value >> 8) & 255) / 255, blue: Double(value & 255) / 255)
    }
}

private struct WizardButtonStyle: ButtonStyle {
    let radius: CGFloat
    let hover: Color
    let still: Bool
    @State private var hovered = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(hover.opacity(hovered ? 1 : 0), in: RoundedRectangle(cornerRadius: radius))
            .scaleEffect(configuration.isPressed && !still ? 0.95 : 1)
            .animation(still ? nil : .timingCurve(0.3, 1.6, 0.5, 1, duration: 0.26), value: configuration.isPressed)
            .animation(still ? nil : .easeOut(duration: 0.16), value: hovered)
            .onHover { hovered = $0 }
    }
}
