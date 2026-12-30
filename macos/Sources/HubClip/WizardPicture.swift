import HubClipCore
import SwiftUI

struct WizardPicture: View {
    struct Found: Equatable {
        let tv: Bool
        let name: String
        /// Two names share the room of one, and a monitor's starts with its maker.
        var short: String { tv ? name : name.split(separator: " ").first.map(String.init) ?? name }
    }

    let view: SetupView
    /// The screens chosen among those found.
    var found: [Found] = []
    let words: WizardWords
    let colors: WizardColors
    let still: Bool

    struct Scene: Equatable {
        let step: SetupStep
        let tv: Bool
        let wired: Bool
        let hub: Bool
        let peer: Bool
        let peerCable: Bool
        let away: Bool
        let tvOnPeer: Bool
        let badge: Bool
        /// An ordinary monitor is drawn smaller than a TV.
        let monitor: Bool
        /// Two screens side by side, also when there are more.
        let split: Bool

        init(_ view: SetupView, found: [Found] = []) {
            step = view.step
            let stage = switch step {
            case .welcome, .check: 9
            case .tvSearch, .tvFound, .tvAllow, .tvNone, .join: 0
            case .hdmi, .hdmiPick, .hdmiTry, .monitorInput, .monitorPick, .monitorSilent: 1
            case .learn, .learned, .learnNone, .learnTrace: 2
            case .code: 3
            }
            let all = step == .welcome
            let choosing = step == .tvFound
            let configured = !all && stage >= 2 ? view.screens : []
            let count = choosing ? found.count : configured.count
            split = count >= 2
            monitor = view.asksMonitor || choosing && found.count == 1 && !found[0].tv
                || configured.count == 1 && configured[0].id != .tv
            // The TV counts as done only once its input is saved.
            tv = all || stage == 1 || !configured.isEmpty || (choosing ? count > 0 : stage == 0 && step != .join)
            wired = view.asksMonitor ? step == .monitorInput : all || stage == 1 || !configured.isEmpty
            hub = all || stage >= 2 && (view.done.hub || stage == 2) || view.joined && stage >= 1 && view.done.hub
            peer = all || [.join, .learn, .learned, .code].contains(step) || step == .check && view.done.peer || view.joined
            peerCable = !view.asksMonitor && (all || split && step == .check
                || view.done.peer && !configured.isEmpty || view.joined && stage >= 1)
            away = view.side == .away || (view.side != .here && view.presses % 2 == 1)
            tvOnPeer = step == .check && wired && view.done.hub && view.done.peer && away
            badge = step == .monitorInput
                || wired && !all && !monitor && !split && step != .hdmiPick && view.input != nil
        }

        var litTV: Bool { wired && step != .hdmiPick }
    }

    var body: some View {
        let scene = Scene(view, found: found)
        let here = words("This Mac")
        let peer = view.peer ?? words("Other one")
        let tvText = switch view.step {
        case .tvSearch: words("Looking…")
        case .tvFound: (scene.split ? found.first?.short : found.first?.name) ?? ""
        case .monitorInput: monitorInput
        case .monitorPick, .monitorSilent: "?"
        case .tvAllow: words("Allow?")
        case .tvNone, .hdmiPick: "?"
        case .hdmi, .hdmiTry: view.hdmiName
        case .join: ""
        default: scene.tvOnPeer ? peer : scene.wired ? here : ""
        }

        let second = view.step == .tvFound ? (found.count > 1 ? found[1].short : "") : scene.tvOnPeer ? peer : here
        let width: CGFloat = scene.split ? 126 : scene.monitor ? 140 : 170
        let top: CGFloat = scene.split ? 21 : scene.monitor ? 17 : 5
        let center: CGFloat = scene.split ? 163 : 232
        let left = center - width / 2
        let badgeWidth: CGFloat = scene.monitor ? 84 : 72

        return ZStack(alignment: .topLeading) {
            cable(HDMI(start: 66, end: left - 1, turn: 22), solid: scene.litTV,
                  blue: scene.litTV && !scene.tvOnPeer, opacity: faint(scene.wired))
            cable(HDMI(start: 398, end: 465 - left, turn: -22), solid: scene.peerCable,
                  blue: scene.tvOnPeer, opacity: faint(scene.peerCable))
            cable(line(from: 120, to: 192, at: 152), solid: true,
                  blue: scene.hub && !scene.away, opacity: faint(scene.hub && scene.step != .learnNone))
            cable(line(from: 344, to: 272, at: 152), solid: true,
                  blue: scene.hub && scene.away, opacity: faint(scene.hub && scene.peer))

            let shown = faint(scene.tv && scene.step != .tvNone && scene.step != .monitorSilent)
            screen(second, x: 464 - center, top: top, width: width, scene)
                .opacity(scene.split ? shown : 0)
            screen(tvText, x: center, top: top, width: width, scene)
                .opacity(shown)

            let mac = outline(12, 122, 108, 60, 17)
            mac.fill(colors.softer)
            mac.stroke(colors.ink, lineWidth: 2.5)
            name(here, x: 66, baseline: 157, width: 88, size: 15, weight: .medium, color: colors.ink)

            let computer = outline(344, 122, 108, 60, 17)
            let peerSolid = scene.peer && scene.step != .code
            ZStack {
                computer.fill(colors.softer)
                computer.stroke(colors.ink, lineWidth: 2.5).opacity(peerSolid ? 1 : 0)
                computer.stroke(colors.ink, style: StrokeStyle(lineWidth: 2.5, dash: [5, 6]))
                    .opacity(peerSolid ? 0 : 1)
            }
            .opacity(faint(scene.peer))
            name(peer, x: 398, baseline: 157, width: 88, size: 15, weight: .medium, color: colors.dim)
                .opacity(scene.peer ? 0 : 1)
            name(peer, x: 398, baseline: 157, width: 88, size: 15, weight: .medium, color: colors.ink)
                .opacity(scene.peer ? 1 : 0)

            ZStack(alignment: .topLeading) {
                let shape = Capsule(style: .circular).path(in: CGRect(x: 192, y: 132, width: 80, height: 40))
                shape.fill(colors.blue).opacity(scene.step == .learn ? 0.2 : 0)
                shape.stroke(colors.ink, lineWidth: 2.5)
                ForEach([219.0, 245.0], id: \.self) { x in
                    Circle().stroke(colors.dim, lineWidth: 2).frame(width: 11, height: 11).position(x: x, y: 152)
                }
                Circle().fill(colors.blue).frame(width: 15, height: 15).position(x: 219, y: 152)
                    .offset(x: scene.away ? 26 : 0)
                    .animation(still ? nil : .timingCurve(0.3, 1.5, 0.5, 1, duration: 0.42), value: scene.away)
            }
            .compositingGroup()
            .opacity(faint(scene.hub && scene.step != .learnNone))

            ZStack(alignment: .topLeading) {
                outline(66 - badgeWidth / 2, 76, badgeWidth, 26, 13).fill(colors.ink)
                name(scene.monitor ? monitorInput : view.hdmiName, x: 66, baseline: 94, width: badgeWidth - 2, size: 13, weight: .semibold, color: colors.onMain)
            }
            .opacity(scene.badge ? 1 : 0)
        }
        .frame(width: 464, height: 200)
        .animation(still ? nil : .easeOut(duration: 0.25), value: scene)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(words("How the screens, both computers and the hub are connected"))
        .accessibilityAddTraits(.isImage)
    }

    private var monitorInput: String { view.monitorInput.map { words.input($0, short: true) } ?? "?" }

    private func screen(_ text: String, x: CGFloat, top: CGFloat, width: CGFloat, _ scene: Scene) -> some View {
        let shape = Box(x: x, top: top, width: width)
        return ZStack(alignment: .topLeading) {
            shape.fill(colors.blue).opacity(scene.litTV ? 0.2 : 0)
            shape.stroke(colors.ink, lineWidth: 2.5)
            Capsule().fill(colors.ink).frame(width: 50.5, height: 2.5).position(x: x, y: 110)
            name(text, x: x, baseline: scene.split ? 67 : scene.monitor ? 65 : 59, width: width - 24,
                 size: scene.split ? 15 : 17, weight: .semibold, color: colors.ink)
        }
        .compositingGroup()
    }

    /// A screen's outline. It ends at the same height whatever its size.
    private struct Box: Shape {
        var x: CGFloat
        var top: CGFloat
        var width: CGFloat
        var animatableData: AnimatablePair<CGFloat, AnimatablePair<CGFloat, CGFloat>> {
            get { .init(x, .init(top, width)) }
            set { (x, top, width) = (newValue.first, newValue.second.first, newValue.second.second) }
        }

        func path(in _: CGRect) -> Path {
            Path(roundedRect: CGRect(x: x - width / 2, y: top, width: width, height: 101 - top), cornerRadius: 15)
        }
    }

    private struct HDMI: Shape {
        let start: CGFloat
        var end: CGFloat
        let turn: CGFloat
        var animatableData: CGFloat {
            get { end }
            set { end = newValue }
        }

        func path(in _: CGRect) -> Path {
            Path {
                $0.move(to: CGPoint(x: start, y: 122))
                $0.addLine(to: CGPoint(x: start, y: 72))
                $0.addQuadCurve(to: CGPoint(x: start + turn, y: 50), control: CGPoint(x: start, y: 50))
                $0.addLine(to: CGPoint(x: end, y: 50))
            }
        }
    }

    private func faint(_ on: Bool) -> Double { on ? 1 : 0.3 }

    private func cable(_ path: some Shape, solid: Bool, blue: Bool, opacity: Double) -> some View {
        let plain = StrokeStyle(lineWidth: 2.5, lineCap: .round)
        let dashes = StrokeStyle(lineWidth: 2.5, lineCap: .round, dash: [1, 8])
        return ZStack {
            path.stroke(colors.ink, style: dashes).opacity(solid ? 0 : 1)
            path.stroke(colors.ink, style: plain).opacity(solid && !blue ? 1 : 0)
            path.stroke(colors.blue, style: plain).opacity(solid && blue ? 1 : 0)
        }
        .opacity(opacity)
    }

    private func line(from x: CGFloat, to end: CGFloat, at y: CGFloat) -> Path {
        Path {
            $0.move(to: CGPoint(x: x, y: y))
            $0.addLine(to: CGPoint(x: end, y: y))
        }
    }

    private func outline(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat, _ radius: CGFloat) -> Path {
        Path(roundedRect: CGRect(x: x, y: y, width: width, height: height), cornerRadius: radius)
    }

    private func name(_ value: String, x: CGFloat, baseline: CGFloat, width: CGFloat, size: CGFloat,
                      weight: Font.Weight, color: Color) -> some View {
        let font = NSFont.systemFont(ofSize: size)
        return Text(value).font(.system(size: size, weight: weight)).foregroundStyle(color)
            .lineLimit(1).truncationMode(.tail).frame(width: width)
            .position(x: x, y: baseline - (font.ascender + font.descender) / 2)
    }
}
