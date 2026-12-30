#if DEBUG
    import HubClipCore
    import SwiftUI

    /// `HubClip --snapshot folder` draws the interface with sample content.
    @MainActor
    enum Snapshot {
        static func runIfAsked() -> Bool {
            let arguments = CommandLine.arguments
            guard let i = arguments.firstIndex(of: "--snapshot"), i + 1 < arguments.count else { return false }
            let hub = HubModel(screens: WizardSamples.screens(WizardWords()))
            let folder = URL(filePath: arguments[i + 1])
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let now = UInt64(Date.now.timeIntervalSince1970 * 1000)
            let sample = folder.appending(path: "sample.png").path(percentEncoded: false)
            let chinese = Locale.preferredLanguages.first?.hasPrefix("zh") == true
            func words(_ english: String, _ other: String) -> ClipContent {
                .text(text: chinese ? other : english)
            }
            let contents: [(ClipContent, String, UInt64)] = [
                (words("The meeting moved to Thursday at 3 pm, same room.", "会议改到周四下午 3 点，地点不变。"), thisMac, 5),
                (.image(path: sample, width: 1760, height: 1240), "PC", 120),
                (.text(text: "cargo test --workspace"), "PC", 360),
                (.text(text: "https://www.rust-lang.org/learn"), thisMac, 1080),
                (words("Bread, olive oil, two lemons, coffee beans", "面包、橄榄油、两个柠檬、咖啡豆"), "PC", 2460),
            ]
            let clips = ClipModel(clips: contents.enumerated().map {
                Clip(id: "\($0)", content: $1.0, source: $1.1, copied: now - $1.2 * 1000, pinned: $0 == 2)
            }, linked: true)
            // What a menu bar and a Dock leave of 720, 1080, 1440 and 2160 lines.
            let screens: [(CGFloat, CGFloat)] = [(1280, 626), (1920, 986), (2560, 1326), (3840, 2046)]
            let state = PanelState()
            state.shown = true
            state.focus = "1"
            Task {
                for (look, name) in [(NSAppearance.Name.aqua, "light"), (.darkAqua, "dark")] {
                    state.picked = []
                    await draw(PanelView(hub: hub, clips: clips, state: state).padding(24), "panel-\(name)", look, folder)
                    state.picked = ["0", "2"]
                    await draw(PanelView(hub: hub, clips: clips, state: state).padding(24), "picked-\(name)", look, folder)
                    let tall = Room()
                    tall.height = 1000
                    await draw(SettingsView(hub: hub, clips: clips, updates: .sample, room: tall, openSetup: { _ in }, sample: true), "settings-\(name)", look, folder)
                    state.picked = []
                    for (width, height) in screens {
                        let area = CGRect(x: 0, y: 0, width: width, height: height)
                        let room = Room()
                        room.height = Fit.settings(in: area.size)
                        let settings = SettingsView(hub: hub, clips: clips, updates: .sample, room: room, openSetup: { _ in }, sample: true)
                        let size = NSHostingView(rootView: settings).fittingSize
                        let at = CGRect(x: area.midX - size.width / 2, y: area.midY - size.height / 2, width: size.width, height: size.height)
                        state.size = Fit.panel(in: area.size)
                        let beside = Fit.beside(at, state.size, in: area)
                        print("\(Int(width))x\(Int(height)): panel \(state.size), settings \(size), apart \(!at.intersects(beside))")
                        let screen = ZStack(alignment: .topLeading) {
                            Color(white: name == "light" ? 0.72 : 0.3)
                            PanelView(hub: hub, clips: clips, state: state).offset(x: beside.minX, y: height - beside.maxY)
                            settings.background(Color(nsColor: .windowBackgroundColor)).offset(x: at.minX, y: height - at.maxY)
                        }
                        await draw(screen.frame(width: width, height: height), "screen-\(Int(width))x\(Int(height))-\(name)", look, folder)
                    }
                    state.size = Fit.panel(in: CGSize(width: 1920, height: 986))
                    for language in ["zh", "en"] {
                        let words = WizardWords(language: language)
                        for fixture in WizardSamples.fixtures(words: words) {
                            let drawing = fixture.drawing(words: words)
                                .environment(\.colorScheme, name == "dark" ? .dark : .light)
                            await draw(drawing, "wizard-\(fixture.name)-\(name)-\(language)", look, folder, wizard: true)
                        }
                    }
                }
                NSApp.terminate(nil)
            }
            return true
        }

        private static func draw(_ view: some View, _ name: String, _ look: NSAppearance.Name, _ folder: URL, wizard: Bool = false) async {
            let host = NSHostingView(rootView: view)
            let window = NSWindow(contentRect: NSRect(origin: .zero, size: host.fittingSize), styleMask: .borderless, backing: .buffered, defer: false)
            window.appearance = NSAppearance(named: look)
            if wizard {
                window.isOpaque = false
                window.backgroundColor = .clear
            }
            window.contentView = host
            window.orderBack(nil)
            if wizard {
                await Task.yield()
                host.layoutSubtreeIfNeeded()
                window.displayIfNeeded()
            } else {
                try? await Task.sleep(for: .seconds(1))
            }
            defer { window.orderOut(nil) }
            guard let bitmap = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
            host.cacheDisplay(in: host.bounds, to: bitmap)
            try? bitmap.representation(using: .png, properties: [:])?.write(to: folder.appending(path: "\(name).png"))
        }
    }
#endif
