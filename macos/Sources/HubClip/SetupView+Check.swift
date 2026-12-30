import SwiftUI

extension WizardView {
    private var rowNames: [String] {
        ["Screens", "Hub button", "Other computer", "Paste for you", "Open at login"]
    }

    var checkRows: some View {
        let values = [
            "", words(view.replug ? "Works; a replug may switch too" : "Known"),
            words("%@, shares the clipboard", view.peer ?? words("Other one")),
        ]
        return VStack(spacing: 0) {
            ForEach(view.screens, id: \.id) { screen in
                checkRow(screen.name, screen.enabled ? .ready : .off, words.input(of: screen), long: true) {}
            }
            ForEach(view.screens.isEmpty ? 0..<3 : 1..<3, id: \.self) { index in
                let ready = view.checked[index]
                checkRow(words(rowNames[index]), ready ? .ready : .missing, ready ? values[index] : words("Skipped")) {
                    if !ready {
                        pill(words("Set Up Now"), .row(index), kind: .small)
                            .accessibilityLabel(words("%@, %@", words("Set Up Now"), words(rowNames[index])))
                    }
                }
            }
            checkRow(words(rowNames[3]), controls.pasteAllowed ? .ready : .notAllowed,
                     words(controls.pasteAllowed ? "Allowed" : "Not yet, and you may leave it")) {
                if !controls.pasteAllowed {
                    pill(words("Allow"), .paste, kind: .small)
                        .accessibilityLabel(words("%@, %@", words("Allow"), words(rowNames[3])))
                }
            }
            checkRow(words(rowNames[4]), controls.login ? .ready : .off, "") {
                Toggle(isOn: Binding(get: { controls.login }, set: { controls.setLogin($0) })) {
                    Text(words(rowNames[4]))
                }
                .toggleStyle(WizardSwitch(colors: colors, still: still || controls.sample))
                .labelsHidden()
                .focusable(interactions: .activate)
                .focused($nativeFocus, equals: .login)
                .focusEffectDisabled()
                .simultaneousGesture(TapGesture().onEnded { controls.focus = .login })
                .overlay { ring(.login, radius: 14) }
                .id(WizardControls.Target.login)
            }
        }
    }

    private func checkRow<Accessory: View>(_ name: String, _ status: Mark, _ value: String, long: Bool = false,
                                           @ViewBuilder accessory: () -> Accessory) -> some View {
        HStack(spacing: 12) {
            mark(status)
            Text(name).font(.system(size: 15, weight: .medium)).lineLimit(1)
                .layoutPriority(long ? 0 : 1)
            Spacer(minLength: 0)
            Text(value).font(.system(size: 15)).foregroundStyle(colors.dim)
                .lineLimit(1)
                .layoutPriority(long ? 1 : 0)
            accessory()
        }
        // Three screens still fit without scrolling.
        .frame(height: view.screens.count > 2 ? 36 : 42)
    }

    enum Mark: String {
        case ready = "Ready (mark)"
        case missing = "Not set up"
        case notAllowed = "Not allowed yet"
        case off = "Off"
    }

    func mark(_ mark: Mark, size: CGFloat = 20) -> some View {
        let scale = size / 24
        return ZStack {
            if mark == .ready {
                Circle().fill(size == 24 ? colors.ink : colors.blue)
                Path {
                    $0.move(to: CGPoint(x: 7 * scale, y: 12.4 * scale))
                    $0.addLine(to: CGPoint(x: 10.4 * scale, y: 15.8 * scale))
                    $0.addLine(to: CGPoint(x: 17 * scale, y: 9 * scale))
                }
                .stroke(size == 24 ? colors.onMain : .white,
                        style: StrokeStyle(lineWidth: (size == 24 ? 2.2 : 2.4) * scale, lineCap: .round, lineJoin: .round))
            } else {
                Circle().inset(by: 1.5 * scale)
                    .stroke(colors.dim, style: StrokeStyle(lineWidth: 2 * scale,
                                                           dash: mark == .missing ? [4 * scale, 4 * scale] : []))
            }
        }
        .frame(width: size, height: size)
        .accessibilityLabel(words(mark.rawValue))
        .accessibilityAddTraits(.isImage)
    }
}

private struct WizardSwitch: ToggleStyle {
    let colors: WizardColors
    let still: Bool

    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            Capsule().fill(configuration.isOn ? colors.ink : colors.soft)
                .overlay(alignment: .leading) {
                    Circle().fill(configuration.isOn ? colors.onMain : colors.ink)
                        .frame(width: 20, height: 20)
                        .offset(x: configuration.isOn ? 22 : 4)
                        .animation(still ? nil : .timingCurve(0.3, 1.5, 0.5, 1, duration: 0.42), value: configuration.isOn)
                }
                .frame(width: 46, height: 28)
        }
        .buttonStyle(.plain)
        .focusEffectDisabled()
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) { configuration.label }
        }
    }
}
