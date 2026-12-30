import HubClipCore
import SwiftUI

struct PanelView: View {
    let hub: HubModel
    let clips: ClipModel
    @Bindable var state: PanelState
    @AppStorage(Preferences.transparency) private var transparency = 0.3
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.accessibilityReduceTransparency) private var solid
    @FocusState private var searching: Bool
    @Namespace private var glide

    private var shown: [Clip] {
        clips.clips.filter { state.filter.allows($0) && $0.matches(state.query) }
    }

    var body: some View {
        let rows = shown
        VStack(spacing: 0) {
            HStack {
                TextField("Search", text: $state.query)
                    .textFieldStyle(.plain)
                    .font(.system(size: 18))
                    .focused($searching)
                Button { state.settings() } label: {
                    Image(systemName: "slider.horizontal.3").frame(width: 36, height: 36).contentShape(.circle)
                }
                .buttonStyle(Springy())
                .accessibilityLabel("Settings…")
            }
            .padding(.leading, 12)
            filters
            list(rows)
            footer(rows)
        }
        // Little or no tint: a halo in the tint's colour keeps text readable.
        .shadow(color: Color(nsColor: .windowBackgroundColor).opacity(transparency > 0.4 && !solid ? transparency * 0.9 : 0), radius: 2)
        .padding(12)
        .frame(width: state.size.width, height: state.size.height)
        .background { Glass(transparency: solid ? 0 : transparency) }
        .clipShape(.rect(cornerRadius: 28, style: .continuous))
        .shadow(color: .black.opacity(0.28), radius: 14, y: 6)
        .scaleEffect(state.shown || still ? 1 : 0.9, anchor: .top)
        .opacity(state.shown ? 1 : 0)
        .animation(still ? nil : state.shown ? .spring(duration: 0.28, bounce: 0.28) : .easeOut(duration: 0.14), value: state.shown)
        .onChange(of: state.session) {
            searching = true
            state.focus = shown.first?.id
        }
        .onChange(of: state.query) { move(to: shown.first?.id) }
        .onChange(of: state.filter) { move(to: shown.first?.id) }
        .onAppear { state.press = press }
    }

    private var filters: some View {
        HStack(spacing: 2) {
            ForEach(PanelState.Filter.allCases, id: \.self) { filter in
                let on = state.filter == filter
                Button { withAnimation(spring) { state.filter = filter } } label: {
                    Text(filter.name)
                        .font(.system(size: 13, weight: on ? .semibold : .regular))
                        .padding(.horizontal, 12).padding(.vertical, 5)
                        .background {
                            if on { Capsule().fill(.primary.opacity(0.13)).matchedGeometryEffect(id: "filter", in: glide) }
                        }
                        .contentShape(.capsule)
                }
                .buttonStyle(Springy())
                .accessibilityAddTraits(on ? .isSelected : [])
            }
            Spacer()
            Button { clips.clear() } label: {
                HStack(spacing: 5) {
                    Image(systemName: "trash").font(.system(size: 12))
                    Text("Clear")
                }
                .font(.system(size: 13))
                .foregroundStyle(.primary.opacity(0.75))
                .padding(.horizontal, 12).padding(.vertical, 5)
                .contentShape(.capsule)
            }
            .buttonStyle(Springy())
            .help("Clears the history and the clipboard, on the other computer too. Pinned items stay.")
        }
        .padding(.vertical, 6)
    }

    private func list(_ rows: [Clip]) -> some View {
        ScrollViewReader { scroller in
            ScrollView {
                LazyVStack(spacing: 2) {
                    ForEach(rows) { clip in
                        Button {
                            // A double click pastes; a single one chooses.
                            if NSApp.currentEvent?.clickCount == 2 { return paste([clip]) }
                            withAnimation(spring) { state.toggle(clip.id) }
                        } label: {
                            Row(clip: clip, order: order(of: clip), focused: state.focus == clip.id, picture: state.size.height / 4, glide: glide)
                        }
                        .buttonStyle(Springy(scale: 0.975))
                        .onHover { if $0 { withAnimation(spring) { state.focus = clip.id } } }
                        .contextMenu {
                            Group {
                                Button("Paste", systemImage: "doc.on.clipboard") { paste([clip]) }
                                Button(clip.pinned ? "Unpin" : "Pin", systemImage: clip.pinned ? "pin.slash" : "pin") {
                                    clips.setPinned(clip, !clip.pinned)
                                }
                                Divider()
                                Button("Delete", systemImage: "trash", role: .destructive) { clips.remove(clip) }
                            }
                            .labelStyle(.titleAndIcon)
                        }
                    }
                }
            }
            .scrollIndicators(.never)
            .onChange(of: state.focus) { _, id in
                if let id, keyMoved { scroller.scrollTo(id) }
            }
        }
        .overlay { if rows.isEmpty { Empty(clips: clips, searching: !state.query.isEmpty || state.filter != .all) } }
        .clipShape(.rect(cornerRadius: 16, style: .continuous))
    }

    @State private var keyMoved = false

    private func footer(_ rows: [Clip]) -> some View {
        let count = state.picked.count
        return HStack(spacing: 10) {
            HubIcon(side: hub.side)
            Text(status).font(.system(size: 13)).lineLimit(1)
            Spacer()
            if count > 0 || hub.follows {
                Button {
                    if count > 0 { pasteChosen(rows) } else { hub.showOnTelevision() }
                } label: {
                    Text(count > 1 ? "Paste \(count) in Order" : count == 1 ? "Paste" : "Show on TV")
                        .font(.system(size: 13, weight: .medium))
                        .contentTransition(.opacity)
                        .foregroundStyle(count > 0 ? AnyShapeStyle(.background) : AnyShapeStyle(.primary))
                        .padding(.horizontal, 16).frame(height: 34)
                        .background(.primary.opacity(count > 0 ? 1 : 0.13), in: .capsule)
                }
                .buttonStyle(Springy())
                .disabled(count == 0 && hub.busy)
                .transition(.opacity)
            }
        }
        .frame(height: 34)
        .padding(.leading, 12).padding(.top, 10)
    }

    private var status: LocalizedStringKey {
        if let problem = clips.problem ?? hub.problem { return "\(problem)" }
        if !hub.anyFollows {
            return hub.screens.isEmpty ? "Clipboard only, no screen set up" : "Clipboard only, screen switching is off"
        }
        if hub.follows, case .unreachable = hub.television { return "TV not reachable" }
        return switch hub.side {
        case .here: "Keyboard and mouse are here"
        case .away: "Keyboard and mouse are on the other computer"
        case .absent: "Hub is not connected"
        case nil: "Looking for the hub"
        }
    }

    private var spring: Animation? { still ? nil : .spring(duration: 0.25, bounce: 0.25) }

    private func order(of clip: Clip) -> Int? { state.picked.firstIndex(of: clip.id).map { $0 + 1 } }

    private func move(to id: String?) { withAnimation(spring) { state.focus = id } }

    private func press(_ key: PanelState.Key) {
        let rows = shown
        switch key {
        case .up: step(-1, rows)
        case .down: step(1, rows)
        case .enter: pasteChosen(rows)
        case .escape: state.close(true)
        case let .number(n): if rows.indices.contains(n - 1) { paste([rows[n - 1]]) }
        }
    }

    private func step(_ by: Int, _ rows: [Clip]) {
        guard !rows.isEmpty else { return }
        let at = rows.firstIndex { $0.id == state.focus } ?? (by > 0 ? -1 : rows.count)
        keyMoved = true
        move(to: rows[min(max(at + by, 0), rows.count - 1)].id)
        Task { keyMoved = false }
    }

    private func pasteChosen(_ rows: [Clip]) {
        let chosen = state.picked.compactMap { id in clips.clips.first { $0.id == id } }
        paste(chosen.isEmpty ? rows.filter { $0.id == state.focus } : chosen)
    }

    /// Never waits for an animation.
    private func paste(_ chosen: [Clip]) {
        guard !chosen.isEmpty else { return }
        state.close(false)
        Paste.paste(chosen, with: clips)
    }
}

private struct Row: View {
    let clip: Clip
    let order: Int?
    let focused: Bool
    let picture: CGFloat
    let glide: Namespace.ID

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            if case let .image(path, _, _) = clip.content { Thumbnail(path: path).frame(height: picture) }
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Text(verbatim: clip.title).font(.system(size: 14)).lineLimit(2)
                Spacer(minLength: 0)
                if clip.pinned { Image(systemName: "pin.fill").font(.system(size: 10)).accessibilityLabel("Pinned") }
                if let order {
                    Text(verbatim: "\(order)")
                        .font(.system(size: 12, weight: .semibold)).monospacedDigit()
                        .foregroundStyle(.background)
                        .frame(minWidth: 20, minHeight: 20)
                        .background(.primary, in: .capsule)
                        .transition(.scale.combined(with: .opacity))
                } else {
                    Text(verbatim: origin)
                        .font(.system(size: 12)).foregroundStyle(.primary.opacity(0.75)).lineLimit(1).fixedSize()
                }
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 11)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background {
            ZStack {
                if order != nil { shape.fill(.primary.opacity(0.13)) }
                if focused { shape.fill(.primary.opacity(0.1)).matchedGeometryEffect(id: "focus", in: glide) }
            }
        }
        .contentShape(shape)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(order == nil ? [] : .isSelected)
    }

    /// Names the computer only when it is the other one.
    private var origin: String {
        let ago = clip.date.formatted(.relative(presentation: .numeric, unitsStyle: .narrow))
        return clip.source == thisMac ? ago : String(localized: "\(clip.source), \(ago)")
    }

    private var shape: RoundedRectangle { .init(cornerRadius: 16, style: .continuous) }
}

private struct Thumbnail: View {
    let path: String
    @State private var image: CGImage?

    var body: some View {
        Color.primary.opacity(0.06)
            .overlay { if let image { Image(decorative: image, scale: 2).resizable().scaledToFill() } }
            .clipShape(.rect(cornerRadius: 10, style: .continuous))
            .task(id: path) { image = await Self.load(path) }
    }

    /// Decodes at the size shown, not the full screenshot.
    private nonisolated static func load(_ path: String) async -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 900]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}

private struct Empty: View {
    let clips: ClipModel
    let searching: Bool

    var body: some View {
        VStack(spacing: 6) {
            if searching {
                Text("Nothing found. Try another word.")
            } else {
                Text("Copy something and it appears here.")
                if clips.needsPermission {
                    Text("Allow HubClip to read what you copy in System Settings, Privacy & Security, Paste from Other Apps.")
                        .font(.system(size: 12)).foregroundStyle(.primary.opacity(0.75))
                }
            }
        }
        .font(.system(size: 14)).multilineTextAlignment(.center).padding(32)
    }
}

/// Liquid Glass where macOS has it, frosted glass before that.
private struct Glass: View {
    let transparency: Double

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 28, style: .continuous)
        ZStack {
            if transparency > 0 {
                if #available(macOS 26, *) {
                    Color.clear.glassEffect(.clear, in: shape)
                } else {
                    shape.fill(.ultraThinMaterial)
                }
            }
            shape.fill(Color(nsColor: .windowBackgroundColor).opacity(1 - transparency))
            shape.strokeBorder(.primary.opacity(0.12))
        }
    }
}

/// Gives a little when pressed and springs back; can be interrupted.
struct Springy: ButtonStyle {
    var scale = 0.94
    @Environment(\.accessibilityReduceMotion) private var still

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !still ? scale : 1)
            .opacity(configuration.isPressed && still ? 0.7 : 1)
            .animation(.spring(duration: 0.22, bounce: 0.4), value: configuration.isPressed)
    }
}

/// The hub and its two lights: this Mac on the left, the other computer on the right.
struct HubIcon: View {
    let side: Side?

    var body: some View {
        Canvas { context, size in Self.draw(side, lit: .blue, line: .primary, in: context, size) }
            .frame(width: 30, height: 16)
            .accessibilityHidden(true)
    }

    private static func draw(_ side: Side?, lit: Color, line: Color, in context: GraphicsContext, _ size: CGSize) {
        let body = CGRect(origin: .zero, size: size).insetBy(dx: 0.75, dy: 0.75)
        context.stroke(Path(roundedRect: body, cornerRadius: body.height / 2), with: .color(line), lineWidth: 1.3)
        for (at, owner) in [(1.0 / 3, Side.here), (2.0 / 3, Side.away)] {
            let on = side == owner, r = on ? 2.6 : 2.1
            let dot = Path(ellipseIn: CGRect(x: size.width * at - r, y: size.height / 2 - r, width: 2 * r, height: 2 * r))
            if on { context.fill(dot, with: .color(lit)) } else { context.stroke(dot, with: .color(line.opacity(0.7)), lineWidth: 1.2) }
        }
    }

    static func menuBar(_ side: Side?) -> NSImage? {
        let renderer = ImageRenderer(content: Canvas { context, size in draw(side, lit: .black, line: .black, in: context, size) }.frame(width: 28, height: 15))
        renderer.scale = 2
        let image = renderer.nsImage
        image?.isTemplate = true
        return image
    }
}
