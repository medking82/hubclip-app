import HubClipCore
import SwiftUI

extension WizardView {
    @ViewBuilder var extra: some View {
        switch view.step {
        case .welcome:
            VStack(spacing: 10) {
                card("Start here", "Neither computer is set up yet", target: .start)
                card("Join the other computer", "It is set up and shows 6 digits", target: .joinCard)
            }
            .padding(.top, 12)
        case .tvFound:
            VStack(spacing: tight ? 8 : 10) {
                ForEach(view.tvs.indices, id: \.self) { n in
                    choice(view.tvs[n], "LG TV", .tv(n), chosen: controls.chosenTV == n)
                }
                ForEach(view.monitors.indices, id: \.self) { n in
                    choice(view.monitors[n], "Monitor, experimental", .monitor(n), chosen: controls.chosenMonitors.contains(n))
                }
            }
            .padding(.top, 8)
            pill(words("My screen isn't here"), .otherTV, kind: .quiet).padding(.leading, 8)
        case .tvAllow:
            pulse("Waiting for the TV", top: 12, dim: false)
        case .tvNone:
            list()
            VStack(alignment: .leading, spacing: 6) {
                let hint = words("Or type the TV's address; its network settings show it")
                Text(hint).font(.system(size: 14)).foregroundStyle(colors.dim)
                addressField(hint)
            }
            .padding(.top, 10)
        case .hdmiPick:
            HStack(spacing: 10) {
                ForEach(1...4, id: \.self) { port($0, "HDMI \($0)", height: 64) }
            }
            .padding(.top, 14)
        case .monitorPick:
            let ports = controls.ports
            VStack(spacing: 10) {
                ForEach(Array(stride(from: 0, to: ports.count, by: 2)), id: \.self) { row in
                    HStack(spacing: 10) {
                        port(ports[row], words.input(UInt8(ports[row])), height: 56)
                        if row + 1 < ports.count {
                            port(ports[row + 1], words.input(UInt8(ports[row + 1])), height: 56)
                        } else {
                            Color.clear.frame(maxWidth: .infinity).frame(height: 56)
                        }
                    }
                }
            }
            .padding(.top, 14)
        case .hdmiTry:
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                line(String(view.secondsLeft), 44, 52, weight: .semibold).monospacedDigit()
                Text(words("seconds until it switches back")).font(.system(size: 15))
            }
            .padding(.top, 14)
        case .learn:
            HStack(spacing: 10) {
                ForEach(1...4, id: \.self) { n in
                    let done = n <= view.presses
                    tile(done ? words(n.isMultiple(of: 2) ? "Back (hub)" : "Gone") : String(n),
                         selected: done, height: 60)
                        .overlay {
                            if !view.settling && n == Int(view.presses) + 1 {
                                RoundedRectangle(cornerRadius: 20).strokeBorder(colors.blue, lineWidth: 2.5)
                            }
                        }
                }
            }
            .padding(.top, 14)
            line(words("HubClip only watches which USB devices change. It sends the hub nothing."), 14, 21)
                .foregroundStyle(colors.dim)
                .padding(.top, 8)
        case .learnNone, .monitorSilent:
            list()
        case .code where !view.digitsOver:
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                let digits = view.digits ?? ""
                Text(digits.count == 6 ? "\(digits.prefix(3)) \(digits.suffix(3))" : "")
                    .font(.system(size: 50, weight: .semibold)).monospacedDigit().tracking(3)
                    .fixedSize()
                Spacer(minLength: 0)
                if view.digits != nil {
                    Text(words("Good for 10 minutes, once"))
                        .font(.system(size: 14)).foregroundStyle(colors.dim).multilineTextAlignment(.trailing)
                }
            }
            .frame(height: 60)
            list(numbered: true).padding(.top, 4)
            if view.digits != nil { pulse("Waiting for the other computer", top: 6) }
        case .join:
            HStack(spacing: 8) {
                ForEach(0..<6, id: \.self) { index in
                    let shape = RoundedRectangle(cornerRadius: 18)
                    WizardDigit(controls: controls, index: index, color: colors.ink)
                        .frame(maxWidth: .infinity)
                        .frame(height: 64)
                        .background(colors.soft, in: shape)
                        .overlay {
                            if controls.digits.firstIndex(of: "") == index {
                                shape.strokeBorder(colors.blue, lineWidth: 2.5).allowsHitTesting(false)
                            }
                        }
                        .overlay { ring(.digit(index), radius: 18) }
                        .opacity(controls.enabled(.digit(index)) ? 1 : 0.55)
                        .id(WizardControls.Target.digit(index))
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(words("6 digits"))
            .padding(.top, 14)
            if controls.model.locked { pulse("Joining", top: 8) }
        case .check:
            checkRows.padding(.top, 6)
        default:
            EmptyView()
        }
    }

    private func card(_ title: String, _ subtitle: String, target: WizardControls.Target) -> some View {
        let primary = target == .start
        return control(target, radius: 20) {
            VStack(alignment: .leading, spacing: 2) {
                line(words(title), 16, 24, weight: .semibold)
                line(words(subtitle), 14, 21).foregroundStyle(primary ? colors.onMain : colors.dim)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.vertical, 15)
            .foregroundStyle(primary ? colors.onMain : colors.ink)
            .background(primary ? colors.ink : colors.soft, in: RoundedRectangle(cornerRadius: 20))
        }
        .accessibilityLabel(words(title))
        .accessibilityHint(words(subtitle))
    }

    /// Three cards still fit without scrolling.
    private var tight: Bool { view.tvs.count + view.monitors.count > 2 }

    private func choice(_ name: String, _ kind: String, _ target: WizardControls.Target, chosen: Bool) -> some View {
        control(target, radius: 20) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(name).font(.system(size: 16, weight: .semibold)).lineLimit(1).frame(height: 24)
                    Text(words(kind)).font(.system(size: 14)).foregroundStyle(colors.dim).frame(height: 21)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                // Keeps its room when it is gone.
                mark(.ready, size: 24).opacity(chosen ? 1 : 0)
            }
            .padding(.vertical, tight ? 8 : 12)
            .padding(.horizontal, 20)
            .background(colors.soft, in: RoundedRectangle(cornerRadius: 20))
        }
        .accessibilityLabel(name)
        .accessibilityHint(words(kind))
        .accessibilityAddTraits(chosen ? [.isToggle, .isSelected] : .isToggle)
    }

    private func port(_ n: Int, _ label: String, height: CGFloat) -> some View {
        let selected = controls.selectedPort == n
        return control(.port(n), radius: 20) { tile(label, selected: selected, height: height) }
            .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func list(numbered: Bool = false) -> some View {
        let entries = words.list(view.step)
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(entries.indices, id: \.self) { i in
                HStack(alignment: .top, spacing: 4) {
                    if numbered {
                        line("\(i + 1).", 15, 27).frame(width: 18, alignment: .trailing)
                    } else {
                        Circle().frame(width: 6, height: 6).padding(.top, 11).padding(.horizontal, 5)
                            .accessibilityHidden(true)
                    }
                    line(entries[i], 15, 27)
                }
            }
        }
        .foregroundStyle(numbered ? colors.ink : colors.dim)
    }

    private func tile(_ label: String, selected: Bool, height: CGFloat) -> some View {
        Text(label).font(.system(size: 16, weight: .semibold))
            .frame(maxWidth: .infinity)
            .frame(height: height)
            .foregroundStyle(selected ? colors.onMain : colors.ink)
            .background(selected ? colors.ink : colors.soft, in: RoundedRectangle(cornerRadius: 20))
    }

    func pulse(_ label: String, top: CGFloat, dim: Bool = true) -> some View {
        HStack(spacing: 10) {
            if still || controls.sample {
                pulseDot
            } else {
                TimelineView(.animation) { time in
                    let phase = time.date.timeIntervalSinceReferenceDate * 2 * .pi / 1.4
                    pulseDot.opacity(0.675 + 0.325 * cos(phase))
                }
            }
            Text(words(label)).font(.system(size: 15)).foregroundStyle(dim ? colors.dim : colors.ink)
        }
        .padding(.top, top)
    }

    private var pulseDot: some View {
        Circle().fill(colors.blue).frame(width: 10, height: 10).accessibilityHidden(true)
    }
}
