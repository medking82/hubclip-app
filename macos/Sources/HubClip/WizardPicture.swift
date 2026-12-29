import HubClipCore
import SwiftUI

struct WizardPicture: View {
    let view: SetupView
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

        init(_ view: SetupView) {
            step = view.step
            let stage = switch step {
            case .welcome, .check: 9
            case .tvSearch, .tvFound, .tvAllow, .tvNone, .join: 0
            case .hdmi, .hdmiPick, .hdmiTry: 1
            case .learn, .learned, .learnNone, .learnTrace: 2
            case .code: 3
            }
            let all = step == .welcome
            // The TV counts as done only once its input is saved.
            tv = all || stage == 1 || stage > 1 && view.done.tv || stage == 0 && step != .join
            wired = all || stage == 1 || stage > 1 && view.done.tv && view.done.input
            hub = all || stage >= 2 && (view.done.hub || stage == 2) || view.joined && stage >= 1 && view.done.hub
            peer = all || [.join, .learn, .learned, .code].contains(step) || step == .check && view.done.peer || view.joined
            peerCable = all || step == .check && view.done.peer && tv || view.joined && stage >= 1
            away = view.side == .away || (view.side != .here && view.presses % 2 == 1)
            tvOnPeer = step == .check && wired && view.done.hub && view.done.peer && away
            badge = wired && !all && step != .hdmiPick && view.input != nil
        }

        var litTV: Bool { wired && step != .hdmiPick }
    }

    var body: some View {
        let scene = Scene(view)
        let here = words("This Mac")
        let peer = view.peer ?? words("Other one")
        let tvText = switch view.step {
        case .tvSearch: words("Looking…")
        case .tvFound: view.tvName
        case .tvAllow: words("Allow?")
        case .tvNone, .hdmiPick: "?"
        case .hdmi, .hdmiTry: view.hdmiName
        case .join: ""
        default: scene.tvOnPeer ? peer : scene.wired ? here : ""
        }

        return ZStack(alignment: .topLeading) {
            cable(hdmi(from: 66, to: 146, turn: 22), solid: scene.litTV,
                  blue: scene.litTV && !scene.tvOnPeer, opacity: faint(scene.wired))
            cable(hdmi(from: 398, to: 318, turn: -22), solid: scene.peerCable,
                  blue: scene.tvOnPeer, opacity: faint(scene.peerCable))
            cable(line(from: 120, to: 192, at: 152), solid: true,
                  blue: scene.hub && !scene.away, opacity: faint(scene.hub && scene.step != .learnNone))
            cable(line(from: 344, to: 272, at: 152), solid: true,
                  blue: scene.hub && scene.away, opacity: faint(scene.hub && scene.peer))

            ZStack(alignment: .topLeading) {
                let shape = outline(147, 5, 170, 96, 15)
                shape.fill(colors.blue).opacity(scene.litTV ? 0.2 : 0)
                shape.stroke(colors.ink, lineWidth: 2.5)
                line(from: 208, to: 256, at: 110)
                    .stroke(colors.ink, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                name(tvText, x: 232, baseline: 59, width: 146, size: 17, weight: .semibold, color: colors.ink)
            }
            .compositingGroup()
            .opacity(faint(scene.tv && scene.step != .tvNone))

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
                outline(30, 76, 72, 26, 13).fill(colors.ink)
                name(view.hdmiName, x: 66, baseline: 94, width: 70, size: 13, weight: .semibold, color: colors.onMain)
            }
            .opacity(scene.badge ? 1 : 0)
        }
        .frame(width: 464, height: 200)
        .animation(still ? nil : .easeOut(duration: 0.25), value: scene)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(words("How the TV, both computers and the hub are connected"))
        .accessibilityAddTraits(.isImage)
    }

    private func faint(_ on: Bool) -> Double { on ? 1 : 0.3 }

    private func cable(_ path: Path, solid: Bool, blue: Bool, opacity: Double) -> some View {
        let plain = StrokeStyle(lineWidth: 2.5, lineCap: .round)
        let dashes = StrokeStyle(lineWidth: 2.5, lineCap: .round, dash: [1, 8])
        return ZStack {
            path.stroke(colors.ink, style: dashes).opacity(solid ? 0 : 1)
            path.stroke(colors.ink, style: plain).opacity(solid && !blue ? 1 : 0)
            path.stroke(colors.blue, style: plain).opacity(solid && blue ? 1 : 0)
        }
        .opacity(opacity)
    }

    private func hdmi(from x: CGFloat, to end: CGFloat, turn: CGFloat) -> Path {
        Path {
            $0.move(to: CGPoint(x: x, y: 122))
            $0.addLine(to: CGPoint(x: x, y: 72))
            $0.addQuadCurve(to: CGPoint(x: x + turn, y: 50), control: CGPoint(x: x, y: 50))
            $0.addLine(to: CGPoint(x: end, y: 50))
        }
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
